use crate::prelude::*;
use crate::ren::tools;
use crate::utils::resolve_within;
use anyhow::Result;
use minijinja::value::Serde;
use minijinja::{Environment, State, Value, context};
use owo_colors::OwoColorize;
use tuack_lib::ren::RenParams;

fn input_file(problem: &ProblemConfig, file_io: bool) -> Result<String, minijinja::Error> {
    Ok(if file_io {
        format!("从文件 _{}.in_ 中读入数据。", problem.name)
    } else {
        "从标准输入读入数据。".to_string()
    })
}

fn output_file(problem: &ProblemConfig, file_io: bool) -> Result<String, minijinja::Error> {
    Ok(if file_io {
        format!("输出到文件 _{}.out_ 中。", problem.name)
    } else {
        "输出到标准输出。".to_string()
    })
}

/// 渲染期间由 `sample.text` 与 `sample.file` 记录的最近引用样例
#[derive(Default)]
struct LastSample(Option<u32>);

impl LastSample {
    fn set(state: &mut State, sample_id: u32) {
        state.get_or_insert_extension(LastSample::default()).0 = Some(sample_id);
    }

    fn get(state: &State) -> Option<u32> {
        state.get_extension::<LastSample>().and_then(|last| last.0)
    }
}

/// 渲染期间 `sample.*` 产生的警告
#[derive(Default)]
struct Warnings(Vec<String>);

impl Warnings {
    fn push(state: &mut State, message: String) {
        state
            .get_or_insert_extension(Warnings::default())
            .0
            .push(message);
    }

    fn to_vec(state: &State) -> Vec<String> {
        state
            .get_extension::<Warnings>()
            .map(|warnings| warnings.0.clone())
            .unwrap_or_default()
    }
}

/// 样例小节标题：题目只有一个样例时省略编号
fn sample_heading(problem: &ProblemConfig, sample_id: u32, kind: Option<&str>) -> String {
    match (problem.samples.len() == 1, kind) {
        (true, Some(kind)) => format!("样例{kind}"),
        (true, None) => "样例".to_string(),
        (false, Some(kind)) => format!("样例 {sample_id} {kind}"),
        (false, None) => format!("样例 {sample_id}"),
    }
}

/// 实现模板函数 `sample.text(id)`：把 `base_path/sample/` 下的样例文件渲染为
/// Markdown 小节；样例配置缺失或文件读取失败时记录警告并返回错误，样例文件不存在时只返回错误
fn handle_sample(
    state: &mut State,
    sample_id: u32,
    problem: &ProblemConfig,
    base_path: &Path,
) -> Result<String, minijinja::Error> {
    debug!("处理 sample 函数 {}", sample_id);

    // 查找样例
    let sample_item = match problem.samples.iter().find(|s| s.id == sample_id) {
        Some(item) => item,
        None => {
            Warnings::push(
                state,
                format!(
                    "在题目 {} 中未找到样例 {}",
                    problem.name.magenta(),
                    sample_id.to_string().cyan()
                ),
            );
            return Err(minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                format!("未找到样例 {}", sample_id),
            ));
        }
    };

    // 构建 Markdown
    let mut md = String::new();

    // 输入部分
    md.push_str(&format!(
        "## {}\n\n",
        sample_heading(problem, sample_id, Some("输入"))
    ));

    let input_file = &sample_item.input_path();

    let input_path =
        resolve_within(base_path, &Path::new("sample").join(input_file)).map_err(|error| {
            minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                format!("无法解析样例 {sample_id} 的输入文件：{error:#}"),
            )
        })?;
    if input_path.exists() {
        match fs::read_to_string(&input_path) {
            Ok(content) => {
                md.push_str("```txt\n");
                md.push_str(&content);
                if !content.ends_with('\n') {
                    md.push('\n');
                }
                md.push_str("```\n\n");
            }
            Err(e) => {
                Warnings::push(state, format!("读取输入文件 {:?} 失败：{}", input_path, e));
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("读取输入文件失败 {}", e),
                ));
            }
        }
    } else {
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("文件不存在 {}", input_path.display()),
        ));
    }

    // 输出部分
    md.push_str(&format!(
        "## {}\n\n",
        sample_heading(problem, sample_id, Some("输出"))
    ));

    let output_file = &sample_item.output_path();

    let output_path =
        resolve_within(base_path, &Path::new("sample").join(output_file)).map_err(|error| {
            minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                format!("无法解析样例 {sample_id} 的输出文件：{error:#}"),
            )
        })?;
    if output_path.exists() {
        match fs::read_to_string(&output_path) {
            Ok(content) => {
                md.push_str("```txt\n");
                md.push_str(&content);
                if !content.ends_with('\n') {
                    md.push('\n');
                }
                md.push_str("```\n");
            }
            Err(e) => {
                Warnings::push(
                    state,
                    format!("读取输出文件失败：{:?} -> {}", output_path, e),
                );
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("读取输出文件失败 {}", e),
                ));
            }
        }
    } else {
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("输出文件不存在 {}", output_path.display()),
        ));
    }

    debug!("成功生成样例 {} 的 Markdown", sample_id);
    LastSample::set(state, sample_id);
    Ok(md)
}

/// 实现模板函数 `sample.file(id)`：生成样例标题与引用选手目录样例文件的语句；样例缺失时仅记录警告
fn handle_sample_file(
    state: &mut State,
    sample_id: u32,
    problem: &ProblemConfig,
) -> Result<String, minijinja::Error> {
    debug!("处理 sample_file 函数 {}", sample_id);

    // 检查样例是否存在
    if !problem.samples.iter().any(|s| s.id == sample_id) {
        Warnings::push(
            state,
            format!(
                "在题目 {} 中未找到样例 {}",
                problem.name.magenta(),
                sample_id.to_string().cyan()
            ),
        );
    }

    let heading = sample_heading(problem, sample_id, None);
    let name = &problem.name;
    let text = format!(
        "## {heading}\n\n见选手目录下的 _{name}/{name}{sample_id}.in_ 与 _{name}/{name}{sample_id}.ans_。"
    );

    debug!("生成文件引用：sample_file({}) -> {}", sample_id, text);
    LastSample::set(state, sample_id);
    Ok(text)
}

/// 实现模板函数 `sample.explain([id])`：生成样例解释小节标题，不传编号时使用最近引用的样例
fn handle_sample_explain(
    state: &mut State,
    sample_id: Option<u32>,
    problem: &ProblemConfig,
) -> Result<String, minijinja::Error> {
    debug!("处理 sample.explain 函数 {:?}", sample_id);

    let sample_id = match sample_id {
        Some(id) => id,
        None => LastSample::get(state).ok_or_else(|| {
            minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                "sample.explain() 前没有样例引用，请先调用 sample.text(id) 或 sample.file(id)，或传入样例编号",
            )
        })?,
    };

    if !problem.samples.iter().any(|s| s.id == sample_id) {
        Warnings::push(
            state,
            format!(
                "在题目 {} 中未找到样例 {}",
                problem.name.magenta(),
                sample_id.to_string().cyan()
            ),
        );
    }

    let text = sample_heading(problem, sample_id, Some("解释"));
    debug!(
        "生成样例解释标题：sample.explain({:?}) -> {}",
        sample_id, text
    );
    Ok(text)
}

fn handle_lua_table(
    path: String,
    problem: &ProblemConfig,
    day: &ContestDayConfig,
    contest: &ContestConfig,
) -> Result<String, minijinja::Error> {
    let full_path = resolve_within(&problem.path, Path::new(&path)).map_err(|error| {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("无法解析 Lua 表格 {path}：{error:#}"),
        )
    })?;
    super::lua::render_template(&full_path, problem, day, contest).map_err(|e| {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("Lua 表格渲染失败：{}", e),
        )
    })
}

/// 模板 `cases` 的取值：接受单个整数或整数序列，返回区间表示的公式
fn cases_value(value: Value) -> Result<String, minijinja::Error> {
    let cases_vec: Vec<i32> = if let Some(i) = value.as_i64() {
        vec![i as i32]
    } else {
        value
            .try_iter()?
            .map(|v| {
                v.as_i64().map(|i| i as i32).ok_or_else(|| {
                    minijinja::Error::new(
                        minijinja::ErrorKind::InvalidOperation,
                        "cases 需要整数或整数序列",
                    )
                })
            })
            .collect::<Result<Vec<i32>, _>>()?
    };
    Ok(tools::cases(&cases_vec))
}

/// 模板 `int_lg`：以整数字符串输出，避免浮点表示
fn int_lg(num: f64) -> String {
    tools::int_lg(num).to_string()
}

/// 构建模板环境与上下文，供 [`render_template`] 渲染
///
/// # 上下文
///
/// `problem`、`day`、`contest`（依次为 [`ProblemConfig`]、[`ContestDayConfig`]、
/// [`ContestConfig`] 的全量视图），`data_cases`、`sample_cases`（测试点与样例列表）。
/// 函数命名空间：
/// - `sample.text(id)` / `sample.file(id)`：样例小节、样例文件小节与文件引用
/// - `sample.explain([id])`：样例解释小节标题；不传编号时使用最近一次 `sample.text`/
///   `sample.file` 引用的样例
/// - `tools.int_lg` / `tools.hn(num, style)` / `tools.comma(num)` / `tools.spaces(num)` /
///   `tools.sci(num)` / `tools.cases(items)`：数字格式化
/// - `statement.input_file()` / `statement.output_file()`：输入输出方式语句
/// - `statement.table(path)`：渲染题目目录下 `path` 处的 Lua 表格
///
/// `tools` 下的函数同时注册为 `tools.` 前缀的过滤器，可用管道写法：`{{ num|tools.comma }}`、
/// `{{ num|tools.spaces }}`、`{{ num|tools.sci }}`、`{{ num|tools.hn("x") }}`、
/// `{{ items|tools.cases }}`。
///
/// `s` 为 `statement` 的别名；题目级 `file_io` 优先于 [`RenParams`] 中的 `file_io`。
///
/// `sample.text` 与 `sample.explain` 在题目只有一个样例时省略标题编号；`sample.text` 与
/// `sample.file` 会记录本次渲染中最近引用的样例，供 `sample.explain()` 使用。
///
/// `sample.*` 产生的警告存放在渲染状态中，由 [`render_template`] 取出返回。返回的环境绑定到
/// `'a`，只能渲染生命周期不短于 `'a` 的模板。
pub fn build_environment<'a>(
    problem: &ProblemConfig,
    day: &ContestDayConfig,
    contest: &ContestConfig,
    base_path: PathBuf,
    params: RenParams,
) -> (Environment<'a>, Value) {
    // 创建环境
    let mut env = Environment::new();
    env.add_filter("tools.int_lg", int_lg);
    env.add_filter("tools.hn", tools::hn);
    env.add_filter("tools.comma", tools::comma);
    env.add_filter("tools.spaces", tools::spaces);
    env.add_filter("tools.sci", tools::sci);
    env.add_filter("tools.cases", cases_value);

    let sample = IndexMap::from([
        (
            "text",
            Value::from_function({
                let problem = problem.clone();
                let base_path = base_path.clone();
                move |state: &mut State, sample_id: u32| -> Result<String, minijinja::Error> {
                    handle_sample(state, sample_id, &problem, &base_path)
                }
            }),
        ),
        (
            "file",
            Value::from_function({
                let problem = problem.clone();
                move |state: &mut State, sample_id: u32| -> Result<String, minijinja::Error> {
                    handle_sample_file(state, sample_id, &problem)
                }
            }),
        ),
        (
            "explain",
            Value::from_function({
                let problem = problem.clone();
                move |state: &mut State,
                      sample_id: Option<u32>|
                      -> Result<String, minijinja::Error> {
                    handle_sample_explain(state, sample_id, &problem)
                }
            }),
        ),
    ]);

    let tools = IndexMap::from([
        ("int_lg", Value::from_function(int_lg)),
        ("hn", Value::from_function(tools::hn)),
        ("comma", Value::from_function(tools::comma)),
        ("spaces", Value::from_function(tools::spaces)),
        ("sci", Value::from_function(tools::sci)),
        ("cases", Value::from_function(cases_value)),
    ]);

    let statement = IndexMap::from([
        (
            "input_file",
            Value::from_function({
                let problem = problem.clone();
                move || -> Result<String, minijinja::Error> {
                    input_file(&problem, problem.file_io.unwrap_or(params.file_io))
                }
            }),
        ),
        (
            "output_file",
            Value::from_function({
                let problem = problem.clone();
                move || -> Result<String, minijinja::Error> {
                    output_file(&problem, problem.file_io.unwrap_or(params.file_io))
                }
            }),
        ),
        (
            "table",
            Value::from_function({
                let problem = problem.clone();
                let day = day.clone();
                let contest = contest.clone();
                move |path: String| -> Result<String, minijinja::Error> {
                    handle_lua_table(path, &problem, &day, &contest)
                }
            }),
        ),
    ]);

    // 创建上下文
    let sample = Value::from_pairs(sample);
    let tools = Value::from_pairs(tools);
    let statement = Value::from_pairs(statement);
    let ctx = context! {
        problem => Serde(AsSerde::<ProblemConfig, FullView>::new(problem.clone())),
        day => Serde(AsSerde::<ContestDayConfig, FullView>::new(day.clone())),
        contest => Serde(AsSerde::<ContestConfig, FullView>::new(contest.clone())),
        data_cases => Serde(&problem.runtime.inherited_data),
        sample_cases => Serde(&problem.runtime.samples),

        sample => sample,
        tools => tools,
        statement => statement.clone(),
        s => statement
    };

    (env, ctx)
}

/// 渲染 MiniJinja 模板源码
///
/// 返回渲染结果与渲染过程中的警告（已带颜色）。模板可用的上下文变量与函数命名空间见
/// [`build_environment`]。
///
/// # Errors
///
/// 模板渲染失败时返回 `Err`：模板语法错误、`sample.text(id)` 的样例配置或样例文件缺失、
/// `sample.explain()` 前没有样例引用、`statement.table(path)` 的 Lua 表格渲染失败，或
/// `tools.cases`（函数与过滤器）收到非整数项。
pub fn render_template(
    template: &str,
    problem: &ProblemConfig,
    day: &ContestDayConfig,
    contest: &ContestConfig,
    base_path: PathBuf,
    params: RenParams,
) -> Result<(String, Vec<String>)> {
    let (env, ctx) = build_environment(problem, day, contest, base_path, params);

    let captured = env.template_from_str(template)?.render_captured(ctx)?;
    Ok((
        captured.output().to_string(),
        Warnings::to_vec(captured.state()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem() -> ProblemConfig {
        serde_json::from_value::<AsSerde<ProblemConfig, FileView>>(serde_json::json!({
            "version": 7,
            "folder": "problem",
            "type": "program",
            "name": "p1",
            "title": "示例题目",
            "time limit": 1.0,
            "memory limit": "256 MiB",
            "dmk": "skip",
            "samples": [],
            "data": [],
            "subtasks": {}
        }))
        .expect("题目配置应可反序列化")
        .into_inner()
    }

    fn day() -> ContestDayConfig {
        serde_json::from_value::<AsSerde<ContestDayConfig, FileView>>(serde_json::json!({
            "version": 7,
            "folder": "day",
            "name": "day1",
            "subdir": [],
            "title": "Day 1",
            "compile": {},
            "start time": [2026, 1, 1, 8, 0, 0],
            "end time": [2026, 1, 1, 13, 0, 0]
        }))
        .expect("比赛日配置应可反序列化")
        .into_inner()
    }

    fn contest() -> ContestConfig {
        serde_json::from_value::<AsSerde<ContestConfig, FileView>>(serde_json::json!({
            "version": 7,
            "folder": "contest",
            "name": "demo",
            "subdir": [],
            "title": "Demo",
            "short title": "Demo"
        }))
        .expect("比赛配置应可反序列化")
        .into_inner()
    }

    fn env_and_ctx() -> (Environment<'static>, Value) {
        build_environment(
            &problem(),
            &day(),
            &contest(),
            PathBuf::from("."),
            RenParams {
                use_pretest: false,
                noi_style: false,
                file_io: false,
            },
        )
    }

    fn sample_problem(ids: &[u32]) -> (tempfile::TempDir, ProblemConfig) {
        let dir = tempfile::tempdir().expect("临时目录应可创建");
        let sample_dir = dir.path().join("sample");
        fs::create_dir_all(&sample_dir).expect("样例目录应可创建");
        for id in ids {
            fs::write(sample_dir.join(format!("{id}.in")), format!("输入 {id}\n"))
                .expect("样例输入应可写入");
            fs::write(sample_dir.join(format!("{id}.ans")), format!("输出 {id}\n"))
                .expect("样例输出应可写入");
        }

        let mut problem = problem();
        problem.path = dir.path().to_path_buf();
        problem.samples = ids
            .iter()
            .map(|&id| SampleItem {
                id,
                input: None,
                output: None,
                args: IndexMap::new(),
                dmk: None,
            })
            .collect();
        (dir, problem)
    }

    fn render(problem: &ProblemConfig, template: &str) -> Result<(String, Vec<String>)> {
        render_template(
            template,
            problem,
            &day(),
            &contest(),
            problem.path.clone(),
            RenParams {
                use_pretest: false,
                noi_style: false,
                file_io: false,
            },
        )
    }

    #[test]
    fn sample_text_omits_number_when_only_one_sample() {
        let (_dir, problem) = sample_problem(&[1]);

        let (rendered, warnings) = render(&problem, "{{ sample.text(1) }}").expect("样例应可渲染");

        assert!(warnings.is_empty());
        assert_eq!(
            rendered,
            "## 样例输入\n\n```txt\n输入 1\n```\n\n## 样例输出\n\n```txt\n输出 1\n```\n"
        );
    }

    #[test]
    fn sample_text_keeps_number_when_multiple_samples() {
        let (_dir, problem) = sample_problem(&[1, 2]);

        let (rendered, _) = render(&problem, "{{ sample.text(1) }}").expect("样例应可渲染");

        assert!(rendered.starts_with("## 样例 1 输入\n\n"));
        assert!(rendered.contains("\n## 样例 1 输出\n\n"));
    }

    #[test]
    fn sample_file_emits_heading() {
        let (_dir, problem) = sample_problem(&[1, 2]);

        let (rendered, warnings) = render(&problem, "{{ sample.file(2) }}").expect("样例应可渲染");

        assert!(warnings.is_empty());
        assert_eq!(
            rendered,
            "## 样例 2\n\n见选手目录下的 _p1/p12.in_ 与 _p1/p12.ans_。"
        );
    }

    #[test]
    fn sample_file_heading_omits_number_when_only_one_sample() {
        let (_dir, problem) = sample_problem(&[1]);

        let (rendered, _) = render(&problem, "{{ sample.file(1) }}").expect("样例应可渲染");

        assert_eq!(
            rendered,
            "## 样例\n\n见选手目录下的 _p1/p11.in_ 与 _p1/p11.ans_。"
        );
    }

    #[test]
    fn sample_explain_uses_last_reference() {
        let (_dir, problem) = sample_problem(&[1, 2]);

        let (rendered, _) = render(&problem, "{{ sample.text(1) }}\n## {{ sample.explain() }}")
            .expect("样例解释应可渲染");
        assert!(rendered.ends_with("## 样例 1 解释"));

        let (rendered, _) = render(&problem, "{{ sample.file(2) }}\n## {{ sample.explain() }}")
            .expect("样例解释应可渲染");
        assert!(rendered.ends_with("## 样例 2 解释"));
    }

    #[test]
    fn sample_explain_accepts_explicit_id() {
        let (_dir, problem) = sample_problem(&[1, 2]);

        let (rendered, warnings) =
            render(&problem, "## {{ sample.explain(2) }}").expect("样例解释应可渲染");

        assert_eq!(rendered, "## 样例 2 解释");
        assert!(warnings.is_empty());
    }

    #[test]
    fn sample_explain_warns_on_unknown_explicit_id() {
        let (_dir, problem) = sample_problem(&[1, 2]);

        let (rendered, warnings) =
            render(&problem, "## {{ sample.explain(3) }}").expect("样例解释应可渲染");

        assert_eq!(rendered, "## 样例 3 解释");
        assert!(warnings.iter().any(|w| w.contains("未找到样例")));
    }

    #[test]
    fn sample_explain_without_reference_fails() {
        let (_dir, problem) = sample_problem(&[1, 2]);

        let error = render(&problem, "## {{ sample.explain() }}").expect_err("缺少样例引用应失败");

        assert!(error.to_string().contains("没有样例引用"));
    }

    #[test]
    fn sample_explain_omits_number_when_only_one_sample() {
        let (_dir, problem) = sample_problem(&[1]);

        let (rendered, _) = render(&problem, "{{ sample.file(1) }}\n## {{ sample.explain() }}")
            .expect("样例解释应可渲染");

        assert!(rendered.ends_with("## 样例解释"));
    }

    #[test]
    fn tools_filters_match_functions() {
        let (env, ctx) = env_and_ctx();

        for (filtered, called) in [
            ("{{ 1234|tools.comma }}", "{{ tools.comma(1234) }}"),
            ("{{ 1234|tools.spaces }}", "{{ tools.spaces(1234) }}"),
            ("{{ 1234|tools.sci }}", "{{ tools.sci(1234) }}"),
            ("{{ 2|tools.int_lg }}", "{{ tools.int_lg(2) }}"),
            (
                "{{ 1000000|tools.hn(\"x\") }}",
                "{{ tools.hn(1000000, \"x\") }}",
            ),
            ("{{ 1000000|tools.hn }}", "{{ tools.hn(1000000) }}"),
            (
                "{{ [1, 2, 3]|tools.cases }}",
                "{{ tools.cases([1, 2, 3]) }}",
            ),
            ("{{ 3|tools.cases }}", "{{ tools.cases(3) }}"),
        ] {
            assert_eq!(
                env.render_str(filtered, ctx.clone()).unwrap(),
                env.render_str(called, ctx.clone()).unwrap(),
                "{filtered}"
            );
        }

        assert_eq!(
            env.render_str("{{ 1000|tools.int_lg }}", ctx.clone())
                .unwrap(),
            "3"
        );
        assert_eq!(
            env.render_str("{{ 1234|tools.comma }}", ctx.clone())
                .unwrap(),
            "1{,}234"
        );
        assert_eq!(
            env.render_str("{{ 1234|tools.spaces }}", ctx.clone())
                .unwrap(),
            "1\\,234"
        );
        assert_eq!(
            env.render_str("{{ 1234|tools.sci }}", ctx).unwrap(),
            "1.234 \\times 10^{3}"
        );
    }
}
