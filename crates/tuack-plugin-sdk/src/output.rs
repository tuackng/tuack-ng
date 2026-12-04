//! 产物转换：把插件产物列表转成可回传的 `OutputSpec`。

use extism_pdk::Error;
use tuack_lib::plugin::OutputSpec;
use tuack_lib::utils::output::OutputFile;

/// 把产物列表转成可回传的 [`OutputSpec`]：文件内容写入 WASI 工作区 `/out/<path>`，资产与
/// 目录原样回传。
///
/// 文件产物要求插件清单声明 `wasi = true`；否则插件内没有 WASI 文件访问。
///
/// # Errors
///
/// 写入文件产物失败时返回 [`Error`]。
#[doc(hidden)]
pub fn __to_specs(files: Vec<OutputFile>) -> Result<Vec<OutputSpec>, Error> {
    let mut specs = Vec::new();
    for file in files {
        match file {
            OutputFile::Asset { path, asset } => {
                specs.push(OutputSpec::Asset { path, asset });
            }
            OutputFile::File { path, mut bytes } => {
                let dest = std::path::Path::new("/out").join(&path);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut f = std::fs::File::create(&dest)?;
                std::io::copy(&mut bytes, &mut f)?;
                specs.push(OutputSpec::File { path });
            }
            OutputFile::Dir(path) => specs.push(OutputSpec::Dir(path)),
        }
    }
    Ok(specs)
}
