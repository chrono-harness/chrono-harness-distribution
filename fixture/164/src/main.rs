use sha2::{Digest, Sha256};
use std::error::Error;
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [program, tool, platform] = args.as_slice() else {
        return Err("expected executable, tool name and mise platform".into());
    };
    let path = PathBuf::from(program);
    let manifest: toml::Table =
        fs::read_to_string(".config/mise/conf.d/chrono-harness.toml")?.parse()?;
    let configured = &manifest["tools"][format!("http:{tool}")];
    let receipt = PathBuf::from(".chrono-harness/state/tool-selection/versions.toml");
    let selected: toml::Table = if receipt.exists() {
        fs::read_to_string(receipt)?.parse()?
    } else {
        toml::Table::new()
    };
    let (version, checksum) = match selected.get(tool) {
        Some(row) => {
            let index = match platform.as_str() {
                "linux-x64" => 1,
                "macos-arm64" => 2,
                _ => return Err("unsupported receipt platform".into()),
            };
            let values = row.as_array().ok_or("malformed selected tool row")?;
            (&values[0], &values[index])
        }
        None => (
            &configured["version"],
            &configured["platforms"][platform]["checksum"],
        ),
    };
    let version = version.as_str().ok_or("non-string version")?;
    let installed = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str());
    if installed != Some(version) {
        return Err(format!("tool {tool} expected version {version}, found {installed:?}").into());
    }
    let digest = Sha256::digest(fs::read(&path)?)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let actual = format!("sha256:{digest}");
    if checksum.as_str() != Some(&actual) {
        return Err(format!("tool {tool} expected {checksum}, received {actual}").into());
    }
    println!("{tool} {version} {platform} {actual}");
    Ok(())
}
