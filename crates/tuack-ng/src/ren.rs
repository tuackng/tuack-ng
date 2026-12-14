use crate::context::gctx;
use crate::prelude::*;
use crate::utils::problem::meta;
use crate::utils::progress::with_spinner;
use clap::Args;
use indexmap::IndexMap;
use indicatif::ProgressBar;
use opener::open;
use tuack_lib::ren::{
    AssetDocument, DateInfo, Problem, RenConfig, RenParams, RenProcessor, RenderDocument,
    SupportLanguage,
};
use tuack_ng_parser::parse;

use tuack_lib::utils::output::resolve_outputs;
use tuack_utils::assets::FsAssetProvider;
use tuack_utils::plugin::manager::RenderOptions;
use tuack_utils::ren::renderers::rewrite_images;
use tuack_utils::ren::template::render_template;

#[derive(Args, Debug)]
#[command(version)]
pub struct RenArgs {
    /// 列出可用模板
    #[arg(long)]
    pub list: bool,

    /// 渲染目标（内置模板名，或插件组件名）
    #[arg(required_unless_present = "list")]
    pub target: Option<String>,

    /// 保留临时目录用于调试
    #[arg(long)]
    pub keep_tmp: bool,

    /// 不自动打开渲染成果
    #[arg(short = 's')]
    pub no_auto_open: bool,
}

/// 解析 day -> contest -> 插件模板的覆盖链，得到最终渲染参数 [`RenParams`]。
fn resolve_ren_params(
    config: &ContestConfig,
    day_config: &ContestDayConfig,
    options: &RenderOptions,
) -> RenParams {
    RenParams {
        use_pretest: day_config
            .use_pretest
            .or(config.use_pretest)
            .unwrap_or(options.use_pretest),
        noi_style: day_config
            .noi_style
            .or(config.noi_style)
            .unwrap_or(options.noi_style),
        file_io: day_config
            .file_io
            .or(config.file_io)
            .unwrap_or(options.file_io),
    }
}

/// 构造自洽渲染配置 [`RenConfig`]（合并 contest 与 day 元信息）
fn build_ren_config(
    config: &ContestConfig,
    day_config: &ContestDayConfig,
    params: RenParams,
) -> Result<RenConfig> {
    let date = if let (Some(start), Some(end)) = (day_config.start_time, day_config.end_time) {
        Some(DateInfo { start, end })
    } else {
        None
    };

    let mut support_languages = Vec::new();
    for (lang_key, compile_options) in &day_config.compile {
        let language_name = gctx()
            .languages
            .get(lang_key)
            .map(|lang| lang.language.clone())
            .ok_or_else(|| user_error!("在语言配置中未找到 {}", lang_key))?;
        support_languages.push(SupportLanguage {
            name: language_name,
            compile_options: compile_options.clone(),
        });
    }

    if day_config.name.is_empty() {
        user_bail!("比赛日 name 不能为空");
    }

    Ok(RenConfig {
        title: config.title.clone(),
        short_title: config.short_title.clone(),
        day_key: day_config.name.clone(),
        dayname: day_config.title.clone(),
        date,
        params,
        support_languages,
    })
}

/// 构造一个比赛日的可渲染文档 [`RenderDocument`] 及 [`FsAssetProvider`] 素材提供者。
fn build_render_document(
    config: &ContestConfig,
    options: &RenderOptions,
    day_config: &ContestDayConfig,
    problem: Option<String>,
    processors: &[Box<dyn RenProcessor>],
    problem_pb: &ProgressBar,
) -> Result<(RenderDocument, FsAssetProvider)> {
    let problems_to_render: IndexMap<String, &ProblemConfig> = match problem {
        Some(ref problem_key) => day_config
            .subconfig
            .get(problem_key)
            .map(|config| {
                info!("渲染指定问题 {}", config.name);
                IndexMap::from([(problem_key.to_string(), config)])
            })
            .context(format!("未找到问题 {}", problem_key))?,
        None => {
            info!("渲染所有问题（共{}个）", day_config.subconfig.len());
            day_config
                .subconfig
                .iter()
                .map(|(k, v)| (k.clone(), v))
                .collect()
        }
    };

    let day_to_render = if problem.is_some() {
        ContestDayConfig {
            subconfig: problems_to_render
                .iter()
                .map(|(k, v)| (k.clone(), (*v).clone()))
                .collect::<IndexMap<_, _>>()
                .into(),
            ..day_config.clone()
        }
    } else {
        day_config.clone()
    };

    let params = resolve_ren_params(config, day_config, options);
    let re = regex::Regex::new(r"<!--[\s\S]*?-->").unwrap();
    let mut assets = FsAssetProvider::new();
    let mut problems = Vec::new();

    for (idx, (_problem_key, problem_config)) in problems_to_render.iter().enumerate() {
        problem_pb.set_message(format!("处理问题 {}", problem_config.name));
        info!("处理问题 {}", problem_config.name);

        let problem_dir = &problem_config.path;
        let statement_path = problem_dir.join("statement.md");
        if !statement_path.exists() {
            user_bail!("未找到题面文件 {}", statement_path.display());
        }

        // 先移除 HTML 注释，再展开模板
        let (content, warnings) = render_template(
            re.replace_all(&fs::read_to_string(&statement_path)?, "")
                .as_ref(),
            problem_config,
            &day_to_render,
            config,
            problem_config.path.clone(),
            params,
        )
        .with_context(|| format!("读取题面文件/展开模板失败（{}）", statement_path.display()))
        .map_err(|error| user_error!("{error:#}"))?;

        if !warnings.is_empty() {
            let joined = warnings
                .iter()
                .map(|w| format!("  {}", w))
                .collect::<Vec<_>>()
                .join("\n");
            msg_warn!(
                "在解析题目 {} 时产生了警告：\n{}",
                problem_config.name.magenta(),
                joined
            );
        }

        let mut ast = parse(&content);
        for processor in processors {
            let output = processor.process(ast)?;
            ast = output.ast;
            if !output.warnings.is_empty() {
                let joined = output
                    .warnings
                    .iter()
                    .map(|w| format!("  {}", w))
                    .collect::<Vec<_>>()
                    .join("\n");
                msg_warn!(
                    "处理器在题目 {} 上产生了警告：\n{}",
                    problem_config.name.magenta(),
                    joined
                );
            }
        }

        let (ast, images) = rewrite_images(ast, &problem_config.path, &mut assets)?;

        problems.push(Problem {
            idx: idx as u64,
            meta: meta(problem_config, day_config),
            document: AssetDocument { ast, images },
        });

        problem_pb.inc(1);
    }

    // 处理注意事项文件
    let precaution_path = config.path.join("precaution.md");
    let precaution = if precaution_path.exists() {
        let ast = parse(&fs::read_to_string(&precaution_path)?);
        info!("处理注意事项文件 {}", precaution_path.display());
        let (ast, images) = rewrite_images(ast, &config.path, &mut assets)?;
        Some(AssetDocument { ast, images })
    } else {
        None
    };

    let config = build_ren_config(config, day_config, params)?;

    Ok((
        RenderDocument {
            config,
            problems,
            precaution,
        },
        assets,
    ))
}

/// 渲染单个比赛日（`problem` 非空时只渲染该题），产物写入 `statements_dir`。
fn ren(
    config: &ContestConfig,
    day_config: &ContestDayConfig,
    problem: Option<String>,
    statements_dir: &Path,
    args: &RenArgs,
) -> Result<()> {
    let target = args.target.as_deref().expect("clap 保证存在 target");
    let tmp = Arc::new(
        tempfile::Builder::new()
            .prefix("tuack-ng-ren-")
            .tempdir()
            .context("创建临时目录失败")?,
    );
    let tmp_dir = tmp.path().to_path_buf();
    info!("创建临时目录 {}", tmp_dir.display());

    let failed = |error: anyhow::Error| -> anyhow::Error {
        let error = error.context("渲染失败");
        msg_error!("{:?}", error);
        msg_info!("保留临时目录 {} 以供调试", tmp_dir.display());
        std::mem::forget(tmp.clone());
        user_error!().into()
    };

    let problem_pb = gctx()
        .multiprogress
        .add(ProgressBar::new(if problem.is_some() {
            1
        } else {
            day_config.subconfig.len() as u64
        }));
    problem_pb.set_style(
        indicatif::ProgressStyle::default_bar()
            .template("  [{bar:40.cyan/blue}] {pos}/{len} {msg}")
            .unwrap()
            .progress_chars("=> "),
    );

    let (renderer, options, processors) = match gctx().plugins.renderer(target, tmp.clone()) {
        Ok(triple) => triple,
        Err(e) => {
            problem_pb.finish_with_message("遇到错误，停止处理");
            if is_reported(&e) {
                return Err(e);
            }
            user_bail!("{e:#}");
        }
    };

    let (doc, assets) = match build_render_document(
        config,
        &options,
        day_config,
        problem,
        &processors,
        &problem_pb,
    ) {
        Ok(pair) => pair,
        Err(e) => {
            problem_pb.finish_with_message("遇到错误，停止处理");
            if is_reported(&e) {
                return Err(e);
            }
            user_bail!("{e:#}");
        }
    };
    problem_pb.finish_and_clear();

    info!("开始渲染 {}", day_config.name);
    let kept = assets.clone();
    let render_result = with_spinner(format!("渲染 {}", day_config.name), || {
        renderer.render(&doc, Box::new(assets))
    });

    let (target, files) = render_result.map_err(failed)?;

    let files = resolve_outputs(files, &kept).map_err(failed)?;

    // 主产物路径：完成提示与自动打开共用同一路径。
    let main_artifact = statements_dir.join(&target);
    crate::utils::filesystem::write_outputs(statements_dir, files).map_err(failed)?;
    msg_info!("结果已保存到 {}", main_artifact.display());

    if !args.no_auto_open {
        let _ = open(&main_artifact);
    }

    if args.keep_tmp {
        msg_info!("保留临时目录 {}", tmp_dir.display());
        // 同上
        std::mem::forget(tmp.clone());
    } else {
        info!("清理临时目录");
    }

    Ok(())
}

pub fn main(args: RenArgs) -> Result<()> {
    if args.list {
        msg!("可用模板：");
        for name in gctx().plugins.template_names() {
            msg!("  {}", name);
        }
        return Ok(());
    }
    let target = args.target.as_deref().expect("clap 保证存在 target");

    let Config {
        config,
        location: current_location,
    } = gctx()
        .config
        .as_ref()
        .ok_or_else(|| user_error!("找不到配置文件"))?;

    let statements_dir = match current_location {
        CurrentLocation::Problem(day_name, problem_name) => Path::new(&config.path)
            .join(day_name)
            .join(problem_name)
            .join("statements"),
        CurrentLocation::Day(day_name) => Path::new(&config.path).join(day_name).join("statements"),
        _ => config.path.join("statements"),
    };

    info!("{}", statements_dir.to_string_lossy());
    if !statements_dir.exists() {
        info!("创建题面输出目录 {}", statements_dir.display());
        fs::create_dir(&statements_dir)?;
    }

    if let Err(e) = gctx().plugins.check_template(target) {
        user_bail!("{e:#}");
    }

    let statements_dir = statements_dir.join(target);
    if !statements_dir.exists() {
        info!("创建 {} 目标输出目录 {}", target, statements_dir.display());
        fs::create_dir_all(&statements_dir)?;
    }

    match &current_location {
        CurrentLocation::Root => {
            let total_days = config.subconfig.len();
            let day_pb = gctx()
                .multiprogress
                .add(ProgressBar::new(total_days as u64));
            day_pb.set_style(
                indicatif::ProgressStyle::default_bar()
                    .template("  [{bar:40.green/blue}] {msg}")
                    .unwrap()
                    .progress_chars("=> "),
            );
            let mut failed = false;
            for (day_count, (day_name, day_config)) in config.subconfig.iter().enumerate() {
                day_pb.set_message(format!("处理第 {}/{} 个比赛日", day_count, total_days));
                match ren(config, day_config, None, &statements_dir, &args) {
                    Ok(()) => {}
                    // 用户问题已在失败点输出，继续处理其余比赛日
                    Err(e) if is_reported(&e) => failed = true,
                    // 未报告的错误 = 未处理的自身问题：立即中止
                    Err(e) => {
                        return Err(e).context(format!("比赛日 {} 渲染失败", day_name));
                    }
                }
                day_pb.inc(1);
            }
            day_pb.finish_with_message("渲染完成！");
            if failed {
                user_bail!();
            }
        }
        CurrentLocation::Day(day) => {
            ren(
                config,
                config.subconfig.get(day).unwrap(),
                None,
                &statements_dir,
                &args,
            )?;
        }
        CurrentLocation::Problem(day, problem) => {
            ren(
                config,
                config.subconfig.get(day).unwrap(),
                Some(problem.to_string()),
                &statements_dir,
                &args,
            )?;
        }
        CurrentLocation::None => user_bail!("没有有效的配置文件"),
    }
    Ok(())
}
