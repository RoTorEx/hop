use std::path::Path;

/// Only the generated bridge requests this status. Other stdout belongs to the caller.
pub const JUMP_STATUS: u8 = 20;

fn bourne_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn activation_command(binary: &Path) -> String {
    let binary = binary.to_string_lossy();
    if cfg!(windows) {
        format!(
            "& {} --shell-init | Out-String | Invoke-Expression",
            powershell_quote(&binary)
        )
    } else {
        format!(
            r#"eval "$(command {} --shell-init)""#,
            bourne_quote(&binary)
        )
    }
}

/// Loading the bridge from the active executable keeps the two compatible
/// even if an update is interrupted between the two filesystem renames.
pub fn loader(binary: &Path) -> String {
    let binary = bourne_quote(&binary.to_string_lossy());
    format!("_hop_init=$(command {binary} --shell-init) && eval \"$_hop_init\"\nunset _hop_init\n")
}

pub fn init(binary: &Path) -> String {
    let dir = binary
        .parent()
        .expect("absolute executable")
        .to_string_lossy();
    let binary = binary.to_string_lossy();
    if cfg!(windows) {
        powershell(&binary, &dir)
    } else {
        bourne(&binary, &dir)
    }
}

fn bourne(binary: &str, dir: &str) -> String {
    let binary = bourne_quote(binary);
    let dir = bourne_quote(dir);
    format!(
        r#"_hop_bin_dir={dir}
case ":$PATH:" in
    *":$_hop_bin_dir:"*) ;;
    *) export PATH="$_hop_bin_dir:$PATH" ;;
esac
unset _hop_bin_dir
unalias hop 2>/dev/null || true
function hop {{
    local output destination hop_status=0 invocation_dir="$PWD"
    output=$(
        local status_code=0
        command {binary} --shell-bridge "$@" || status_code=$?
        printf '.'
        exit "$status_code"
    ) || hop_status=$?
    output=${{output%.}}
    if [ "$hop_status" -ne {JUMP_STATUS} ]; then
        printf '%s' "$output"
        return "$hop_status"
    fi
    destination=${{output%$'\n'}}
    if [ ! -d "$destination" ]; then
        command {binary} --record-jump-failed || true
        printf '%s\n' "hop: invalid destination: $destination" >&2
        return 1
    fi
    builtin cd -- "$destination" || {{
        hop_status=$?
        command {binary} --record-jump-failed || true
        return "$hop_status"
    }}
    command {binary} --record-jump "$destination" --record-from "$invocation_dir" || true
}}"#
    )
}

fn powershell(binary: &str, dir: &str) -> String {
    let binary = powershell_quote(binary);
    let dir = powershell_quote(dir);
    format!(
        r#"& {{
    $dir = {dir}
    if (($env:Path -split ';') -notcontains $dir) {{ $env:Path = "$dir;$env:Path" }}
}}
function global:hop {{
    $invocationDir = (Get-Location).ProviderPath
    $previousEncoding = [Console]::OutputEncoding
    $PSNativeCommandUseErrorActionPreference = $false
    try {{
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()
        $output = & {binary} --shell-bridge @args
        $hopStatus = $LASTEXITCODE
        if ($hopStatus -ne {JUMP_STATUS}) {{
            $global:LASTEXITCODE = $hopStatus
            return $output
        }}
        try {{
            if (-not (Test-Path -LiteralPath $output -PathType Container)) {{ throw "Invalid directory" }}
            Set-Location -LiteralPath $output -ErrorAction Stop
        }} catch {{
            & {binary} --record-jump-failed
            $global:LASTEXITCODE = 1
            Write-Error "hop: invalid destination: $output"
            return
        }}
        & {binary} --record-jump $output --record-from $invocationDir
        $global:LASTEXITCODE = 0
    }} finally {{
        [Console]::OutputEncoding = $previousEncoding
    }}
}}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_bridges_quote_the_install_path_and_preserve_machine_output() {
        let path = "/kit's home/bin/hop";
        let sh = bourne(path, "/kit's home/bin");
        let ps = powershell(path, "/kit's home/bin");
        assert!(sh.contains(r#"'/kit'"'"'s home/bin/hop'"#));
        assert!(ps.contains("'/kit''s home/bin/hop'"));
        for bridge in [&sh, &ps] {
            assert!(bridge.contains("--shell-bridge") && bridge.contains("--record-jump-failed"));
        }
    }
}
