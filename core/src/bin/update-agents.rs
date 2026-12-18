// SPDX-License-Identifier: MIT

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;
use std::process::Command;

use base64::{engine::general_purpose::STANDARD, Engine};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256, Sha512};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn guix_base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"0123456789abcdfghijklmnpqrsvwxyz";
    (0..(bytes.len() * 8).div_ceil(5))
        .rev()
        .map(|digit| {
            let (index, offset) = (digit * 5 / 8, digit * 5 % 8);
            let word = u16::from_le_bytes([bytes[index], *bytes.get(index + 1).unwrap_or(&0)]);
            char::from(ALPHABET[((word >> offset) & 31) as usize])
        })
        .collect()
}

fn fetch(url: &str) -> Result<Vec<u8>> {
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--",
            url,
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(format!("fetching {url}: {}", output.status).into());
    }
    Ok(output.stdout)
}

fn json(url: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fetch(url)?)?)
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("registry metadata is missing {key}").into())
}

fn npm(name: &str, version: &str) -> Result<Value> {
    json(&format!(
        "https://registry.npmjs.org/{}/{version}",
        name.replace('/', "%2F")
    ))
}

fn origin(url: &str, file: &str, hash: &[u8]) -> String {
    format!(
        "(origin\n         (method url-fetch)\n         (uri {url:?})\n         (file-name {file:?})\n         (sha256 (base32 \"{}\")))",
        guix_base32(hash),
    )
}

fn npm_origin(name: &str, version: &str) -> Result<String> {
    let metadata = npm(name, version)?;
    let dist = &metadata["dist"];
    let url = field(dist, "tarball")?;
    let parsed = url::Url::parse(url)?;
    let file = parsed
        .path_segments()
        .and_then(Iterator::last)
        .ok_or("missing tarball filename")?;
    let (algorithm, expected) = field(dist, "integrity")?
        .split_once('-')
        .ok_or("bad npm checksum")?;
    eprintln!("fetching {url}");
    let data = fetch(url)?;
    let hash = Sha256::digest(&data);
    let actual = match algorithm {
        "sha512" => STANDARD.encode(Sha512::digest(&data)),
        "sha384" => STANDARD.encode(sha2::Sha384::digest(&data)),
        "sha256" => STANDARD.encode(hash),
        _ => return Err(format!("unsupported npm checksum {algorithm}").into()),
    };
    if actual != expected {
        return Err(format!("{url}: checksum mismatch").into());
    }
    Ok(origin(url, file, &hash))
}

fn applies(requirement: &str) -> Result<bool> {
    let Some((_, marker)) = requirement.split_once(';') else {
        return Ok(true);
    };
    // Markers supported by the pinned CPython 3.12 Linux requirements.
    let marker = marker.trim().replace('\'', "\"");
    if marker.contains("sys_platform == \"linux\"") {
        return Ok(true);
    }
    if [
        "sys_platform == \"win32\"",
        "sys_platform == \"emscripten\"",
        "sys_platform == \"darwin\"",
        "platform_python_implementation != \"CPython\"",
    ]
    .iter()
    .any(|m| marker.contains(m))
    {
        return Ok(false);
    }
    if [
        "sys_platform != \"emscripten\"",
        "platform_python_implementation == \"CPython\"",
        "implementation_name != \"PyPy\"",
    ]
    .iter()
    .any(|m| marker.contains(m))
    {
        return Ok(true);
    }
    Err(format!("unknown marker: {requirement}").into())
}

fn wheel(files: &Value) -> Result<String> {
    let native = Regex::new(r"^(cp312-cp312|cp3\d+-abi3)-.*manylinux.*x86_64")?;
    let mut compatible = None;
    for file in files.as_array().ok_or("missing PyPI files")? {
        if file["packagetype"] != "bdist_wheel" {
            continue;
        }
        let name = field(file, "filename")?;
        let tag = name.strip_suffix(".whl").unwrap_or(name);
        let tag = tag
            .rsplitn(4, '-')
            .nth(3)
            .map_or(tag, |prefix| &tag[prefix.len() + 1..]);
        if matches!(tag, "py3-none-any" | "py2.py3-none-any") {
            compatible = Some(file);
            break;
        }
        if compatible.is_none() && native.is_match(tag) {
            compatible = Some(file);
        }
    }
    let file = compatible.ok_or("no compatible CPython 3.12 Linux wheel")?;
    let hex = field(&file["digests"], "sha256")?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid PyPI checksum".into());
    }
    let hash = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(origin(field(file, "url")?, field(file, "filename")?, &hash))
}

fn vibe() -> Result<(String, Vec<String>)> {
    let top = json("https://pypi.org/pypi/mistral-vibe/json")?;
    let mut wheels = vec![wheel(&top["urls"])?];
    for requirement in top["info"]["requires_dist"]
        .as_array()
        .ok_or("missing PyPI requirements")?
    {
        let requirement = requirement.as_str().ok_or("invalid PyPI requirement")?;
        if applies(requirement)? {
            let pin = requirement.split(';').next().unwrap_or("").trim();
            let (name, version) = pin
                .split_once("==")
                .ok_or_else(|| format!("not pinned: {requirement}"))?;
            let metadata = json(&format!("https://pypi.org/pypi/{name}/{version}/json"))?;
            wheels.push(wheel(&metadata["urls"]).map_err(|e| format!("{name} {version}: {e}"))?);
        }
    }
    Ok((field(&top["info"], "version")?.to_owned(), wheels))
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let check = match args.as_slice() {
        [] => false,
        [arg] if arg == "--check" => true,
        _ => return Err("usage: update-agents [--check]".into()),
    };
    let claude = npm("@anthropic-ai/claude-code", "latest")?;
    let codex = npm("@openai/codex", "latest")?;
    let gemini = npm("@google/gemini-cli", "latest")?;
    let opencode = npm("opencode-ai", "latest")?;
    let claude = field(&claude, "version")?;
    let codex = field(&codex, "version")?.trim_end_matches("-linux-x64");
    let pty = field(
        &gemini["optionalDependencies"],
        "@lydell/node-pty-linux-x64",
    )?;
    let gemini = field(&gemini, "version")?;
    let opencode = field(&opencode, "version")?;
    let (vibe, wheels) = vibe()?;
    println!("claude-code {claude}\ncodex {codex}\ngemini-cli {gemini}\nopencode {opencode}\nmistral-vibe {vibe} ({} wheels)", wheels.len());
    if check {
        return Ok(());
    }

    let values = BTreeMap::from([
        ("CLAUDE_VERSION", claude.to_owned()),
        (
            "CLAUDE_SOURCE",
            npm_origin("@anthropic-ai/claude-code-linux-x64", claude)?,
        ),
        ("CODEX_VERSION", codex.to_owned()),
        (
            "CODEX_SOURCE",
            npm_origin("@openai/codex", &format!("{codex}-linux-x64"))?,
        ),
        ("GEMINI_VERSION", gemini.to_owned()),
        ("GEMINI_SOURCE", npm_origin("@google/gemini-cli", gemini)?),
        ("OPENCODE_VERSION", opencode.to_owned()),
        (
            "OPENCODE_SOURCE",
            npm_origin("opencode-linux-x64", opencode)?,
        ),
        ("PTY_SOURCE", npm_origin("@lydell/node-pty", pty)?),
        (
            "PTY_LINUX_SOURCE",
            npm_origin("@lydell/node-pty-linux-x64", pty)?,
        ),
        ("VIBE_VERSION", vibe),
        (
            "VIBE_WHEELS",
            wheels
                .iter()
                .map(|wheel| format!("   {}", wheel.replace("\n         ", "\n          ")))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    ]);
    let template = include_str!("../../tools/gbx-agents.scm.in");
    let placeholders = Regex::new(r"@([A-Z_]+)@")?;
    for placeholder in placeholders.captures_iter(template) {
        if !values.contains_key(&placeholder[1]) {
            return Err(format!("missing template value {}", &placeholder[1]).into());
        }
    }
    let text = placeholders.replace_all(template, |capture: &regex::Captures<'_>| {
        values[&capture[1]].clone()
    });
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.guix/modules/gbx-agents.scm");
    gbx::util::write_atomic(&out, text.as_bytes(), 0o644)?;
    eprintln!("wrote {}", out.display());
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("update-agents: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
