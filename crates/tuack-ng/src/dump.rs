use crate::prelude::*;
use crate::utils::problem::meta;
use clap::Args;
use path_slash::PathExt;
use tuack_lib::dump::{
    DumpCase, DumpChecker, DumpConfig, DumpDocument, DumpProblem, DumpSample, DumpSubtask,
    ScorePolicy,
};

use tuack_lib::utils::asset::Asset;
use tuack_lib::utils::output::resolve_outputs;
use tuack_utils::assets::FsAssetProvider;
use tuack_utils::utils::{resolve_relative_within, resolve_within};
use walkdir::WalkDir;

#[derive(Args, Debug)]
#[command(version)]
pub struct DumpArgs {
    /// 列出可用导出器
    #[arg(long)]
    pub list: bool,

    /// 导出目标（内置名，或插件组件名）
    #[arg(required_unless_present = "list")]
    pub target: Option<String>,
}

/// 递归枚举 down/ 目录的附加文件，并登记为资源
fn collect_extra_down(
    dir: &Path,
    assets: &mut FsAssetProvider,
) -> Result<IndexMap<PathBuf, Asset>> {
    let mut files = IndexMap::new();
    for entry in WalkDir::new(dir).min_depth(1).sort_by_file_name() {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(dir)?.to_slash_lossy();
        files.insert(
            PathBuf::from(format!("down/{rel}")),
            assets.allocate(entry.path().to_path_buf()),
        );
    }
    Ok(files)
}

/// 从 config 提取 day 级导出文档 [`DumpDocument`] 及其 [`FsAssetProvider`] 素材提供者。
fn build_dump_document(
    contest: &ContestConfig,
    day: &ContestDayConfig,
    daynum: usize,
) -> Result<(DumpDocument, FsAssetProvider)> {
    let compile = day
        .compile
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let mut assets = FsAssetProvider::new();
    let mut problems = Vec::new();
    for (idx, (_, prob)) in day.subconfig.iter().enumerate() {
        let data_base = prob.path.join("data");
        let data = match prob
            .runtime
            .data
            .iter()
            .map(|case| {
                let input = resolve_relative_within(&data_base, Path::new(&case.input))
                    .with_context(|| {
                        format!(
                            "无法解析题目 {} 的数据点 {} 输入文件 {}",
                            prob.name, case.id, case.input
                        )
                    })?;
                let output = resolve_relative_within(&data_base, Path::new(&case.output))
                    .with_context(|| {
                        format!(
                            "无法解析题目 {} 的数据点 {} 输出文件 {}",
                            prob.name, case.id, case.output
                        )
                    })?;
                Ok(DumpCase {
                    id: case.id,
                    score: case.score,
                    subtask: case.subtask,
                    input: assets.allocate(data_base.join(&input)),
                    output: assets.allocate(data_base.join(&output)),
                })
            })
            .collect::<Result<Vec<_>>>()
        {
            Ok(data) => data,
            Err(error) => user_bail!("{error:#}"),
        };

        let subtasks = prob
            .runtime
            .subtasks
            .iter()
            .map(|(k, st)| {
                (
                    *k,
                    DumpSubtask {
                        items: st.items.clone(),
                        max_score: st.max_score,
                        policy: match st.policy {
                            tuack_config::ScorePolicy::Sum => ScorePolicy::Sum,
                            tuack_config::ScorePolicy::Min => ScorePolicy::Min,
                            tuack_config::ScorePolicy::Max => ScorePolicy::Max,
                        },
                    },
                )
            })
            .collect();

        let sample_base = prob.path.join("sample");
        let samples = match prob
            .samples
            .iter()
            .map(|s| {
                let input_path = s.input_path();
                let output_path = s.output_path();
                let input = resolve_relative_within(&sample_base, Path::new(&input_path))
                    .with_context(|| {
                        format!(
                            "无法解析题目 {} 的样例 {} 输入文件 {}",
                            prob.name, s.id, input_path
                        )
                    })?;
                let output = resolve_relative_within(&sample_base, Path::new(&output_path))
                    .with_context(|| {
                        format!(
                            "无法解析题目 {} 的样例 {} 输出文件 {}",
                            prob.name, s.id, output_path
                        )
                    })?;
                Ok(DumpSample {
                    input: assets.allocate(sample_base.join(&input)),
                    output: assets.allocate(sample_base.join(&output)),
                })
            })
            .collect::<Result<Vec<_>>>()
        {
            Ok(samples) => samples,
            Err(error) => user_bail!("{error:#}"),
        };

        let checker = match prob.checker.as_ref() {
            Some(c) => {
                let source = assets.allocate(
                    resolve_within(&prob.path, Path::new(&c.data.source)).with_context(|| {
                        format!("无法解析题目 {} 的校验器源码 {}", prob.name, c.data.source)
                    })?,
                );
                let mut deps = IndexMap::new();
                for dep in &c.data.deps {
                    let path = resolve_within(&prob.path, Path::new(dep)).with_context(|| {
                        format!("无法解析题目 {} 的校验器依赖 {}", prob.name, dep)
                    })?;
                    deps.insert(PathBuf::from(dep), assets.allocate(path));
                }
                Some(DumpChecker { source, deps })
            }
            None => None,
        };

        let extra_dir = prob.path.join("down");
        let extra_down = if extra_dir.exists() {
            collect_extra_down(&extra_dir, &mut assets)?
        } else {
            IndexMap::new()
        };

        problems.push(DumpProblem {
            idx: idx as u64,
            meta: meta(prob, day),
            data,
            subtasks,
            samples,
            extra_down,
            checker,
        });
    }

    Ok((
        DumpDocument {
            config: DumpConfig {
                contest_name: contest.name.clone(),
                day_name: day.name.clone(),
                dayidx: daynum,
                compile,
            },
            problems,
        },
        assets,
    ))
}

fn dump_main(
    contest: &ContestConfig,
    day: &ContestDayConfig,
    daynum: usize,
    target: &str,
) -> Result<()> {
    let (doc, assets) = match build_dump_document(contest, day, daynum) {
        Ok(pair) => pair,
        Err(e) if is_reported(&e) => {
            return Err(e);
        }
        Err(e) => {
            user_bail!("{e:#}");
        }
    };
    let dump_dir = day.path.join("dump");

    let tmp = Arc::new(
        tempfile::Builder::new()
            .prefix("tuack-ng-dump-")
            .tempdir()
            .context("创建临时目录失败")?,
    );

    let dumper = match gctx().plugins.dumper(target, tmp.clone()) {
        Ok(dumper) => dumper,
        Err(e) => user_bail!("{e:#}"),
    };

    let failed = |error: anyhow::Error| -> anyhow::Error {
        let error = error.context("导出失败");
        msg_error!("{:?}", error);
        msg_info!("保留临时目录 {} 以供调试", tmp.path().display());
        std::mem::forget(tmp.clone());
        user_error!().into()
    };

    let kept = assets.clone();
    let (files, warnings) = dumper.dump(&doc, Box::new(assets)).map_err(failed)?;

    for warning in &warnings {
        msg_warn!("{}", warning);
    }

    let files = resolve_outputs(files, &kept).map_err(failed)?;

    let out_dir = dump_dir.join(target);
    if out_dir.exists() {
        fs::remove_dir_all(&out_dir)?;
    }
    fs::create_dir_all(&out_dir)?;

    crate::utils::filesystem::write_outputs(&out_dir, files).map_err(failed)?;
    msg_info!("导出完成，输出目录 {}", out_dir.display());

    Ok(())
}

pub fn main(args: DumpArgs) -> Result<()> {
    if args.list {
        msg!("可用导出器：");
        for name in gctx().plugins.dumper_names() {
            msg!("  {}", name);
        }
        return Ok(());
    }
    let target = args.target.as_deref().expect("clap 保证存在 target");
    if let Err(e) = gctx().plugins.check_dumper(target) {
        user_bail!("{e:#}");
    }
    if gctx().config.is_none() {
        user_bail!("没有有效的配置文件");
    }
    let config = gctx().config.clone().unwrap();
    match config.location {
        CurrentLocation::None => user_bail!("此命令必须在工程下执行"),
        CurrentLocation::Problem(_, _) => user_bail!("此命令不能在题目下执行"),
        CurrentLocation::Day(day) => {
            dump_main(
                &config.config,
                config.config.subconfig.get(&day).unwrap(),
                1,
                target,
            )?;
        }
        CurrentLocation::Root => {
            let mut failed = false;
            for (idx, (_, day_config)) in config.config.subconfig.iter().enumerate() {
                match dump_main(&config.config, day_config, idx + 1, target) {
                    Ok(()) => {}
                    // 用户问题已在失败点输出，继续处理其余比赛日
                    Err(e) if is_reported(&e) => failed = true,
                    // 未报告的错误 = 未处理的自身问题：立即中止
                    Err(e) => {
                        return Err(e).context(format!("比赛日 {} 导出失败", day_config.name));
                    }
                }
            }
            if failed {
                user_bail!();
            }
        }
    }

    Ok(())
}
