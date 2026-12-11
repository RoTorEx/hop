use super::{Workspace, install_test_binary, ok, routes, save, stdout};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, open},
    io::{Errno, FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{LocalModes, tcgetattr},
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);

struct Terminal {
    child: Child,
    master: File,
    slave: Option<File>,
    transcript: Vec<u8>,
    cursor: usize,
}

impl Terminal {
    fn start(mut command: Command) -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let path = ptsname(&master, Vec::new()).unwrap();
        let slave = File::from(
            open(
                path.as_c_str(),
                OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .unwrap(),
        );
        let child = command
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave.try_clone().unwrap()))
            .spawn()
            .unwrap();
        Self {
            child,
            master: File::from(master),
            slave: Some(slave),
            transcript: Vec::new(),
            cursor: 0,
        }
    }

    fn read(&mut self, deadline: Instant) -> bool {
        let timeout =
            Timespec::try_from(deadline.saturating_duration_since(Instant::now())).unwrap();
        let ready = poll(
            &mut [PollFd::new(&self.master, PollFlags::IN)],
            Some(&timeout),
        )
        .unwrap();
        assert!(ready > 0, "Terminal timed out. Output: {:?}", self.output());
        let mut buffer = [0; 4096];
        let size = match self.master.read(&mut buffer) {
            Ok(size) => size,
            // Linux reports EIO after the last slave descriptor closes.
            Err(error) if error.raw_os_error() == Some(Errno::IO.raw_os_error()) => 0,
            Err(error) => panic!("Cannot read terminal: {error}"),
        };
        self.transcript.extend_from_slice(&buffer[..size]);
        size > 0
    }

    fn output(&self) -> String {
        String::from_utf8_lossy(&self.transcript).replace("\r\n", "\n")
    }

    fn expect(&mut self, text: &str) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(position) = self.transcript[self.cursor..]
                .windows(text.len())
                .position(|window| window == text.as_bytes())
            {
                self.cursor += position + text.len();
                return;
            }
            assert!(
                self.read(deadline),
                "Missing {text:?} in {:?}",
                self.output()
            );
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        let deadline = Instant::now() + TIMEOUT;
        let slave = self.slave.as_ref().unwrap();
        // The prompt is printed just before raw mode is enabled.
        while tcgetattr(slave)
            .unwrap()
            .local_modes
            .contains(LocalModes::ICANON)
        {
            assert!(Instant::now() < deadline, "Hop did not enter raw mode");
            thread::sleep(Duration::from_millis(5));
        }
        self.master.write_all(bytes).unwrap();
    }

    fn finish(mut self) -> (ExitStatus, String) {
        drop(self.slave.take());
        let deadline = Instant::now() + TIMEOUT;
        while self.read(deadline) {}
        (self.child.wait().unwrap(), self.output())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn terminal_command(workspace: &Workspace, program: &Path) -> Command {
    let mut command = workspace.command(program);
    command.env_remove("NO_COLOR").env("TERM", "xterm-256color");
    command
}

fn work_fixture(workspace: &Workspace) -> PathBuf {
    let work = workspace.0.join("work");
    for item in ["alpha", "bravo"] {
        fs::create_dir_all(work.join(item).join(".git")).unwrap();
    }
    save(
        &workspace.0.join(".hop"),
        &[routes(&work, "work", false, &["alpha", "bravo"])],
    );
    work
}

#[test]
fn colors_reach_the_terminal_and_respect_color_preferences() {
    let w = Workspace::new();
    let work = work_fixture(&w);
    let binary = Path::new(env!("CARGO_BIN_EXE_hop"));
    let mut history = String::from("version = 2\n");
    for (name, count) in [("alpha", 12), ("bravo", 1)] {
        history.push_str(&format!(
            "[[projects]]\nname = '{name}'\npath = {}\njumps = {count}\n",
            serde_json::json!(work.join(name))
        ));
    }
    fs::write(w.0.join(".hop/history.toml"), history).unwrap();

    let command = |args: &[&str]| {
        let mut command = terminal_command(&w, binary);
        command.args(args);
        command
    };
    let terminal = |args: &[&str]| {
        let (status, output) = Terminal::start(command(args)).finish();
        assert!(status.success(), "{status}: {output:?}");
        output
    };
    let version = format!(
        "\x1b[1mHop\x1b[0m \x1b[2mv{}\x1b[0m",
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(terminal(&["--version"]).trim_end(), version);
    let help = terminal(&["--help"]);
    assert!(help.starts_with(&version), "{help:?}");
    for heading in ["Usage", "Commands", "Options"] {
        assert!(help.contains(&format!("\x1b[94m{heading}")), "{help:?}");
    }
    let menu = terminal(&["list", "work"]);
    for part in [
        "\x1b[33m*",
        "\x1b[94mProjects (work)",
        "\x1b[33mA\x1b[0m.",
        "\x1b[1mwork",
        "\x1b[36m 1)\x1b[0m \x1b[32malpha",
    ] {
        assert!(menu.contains(part), "Missing {part:?} in {menu:?}");
    }
    let frequent = terminal(&["list", "work", "--frequent"]);
    for part in [
        "\x1b[94mFrequent projects (work)",
        "\x1b[2m12 jumps",
        "\x1b[2m 1 jump",
    ] {
        assert!(frequent.contains(part), "Missing {part:?} in {frequent:?}");
    }

    for args in [["--no-color", "--help"], ["--version", "--no-color"]] {
        let output = terminal(&args);
        assert!(
            output.starts_with("Hop v") && !output.contains('\x1b'),
            "{output:?}"
        );
    }
    for (variable, value) in [("NO_COLOR", "1"), ("TERM", "dumb")] {
        let mut command = command(&["list", "work"]);
        command.env(variable, value);
        let (status, output) = Terminal::start(command).finish();
        assert!(
            status.success() && output.contains("Projects (work)"),
            "{output:?}"
        );
        assert!(!output.contains('\x1b'), "{variable}={value}: {output:?}");
    }
    let piped = ok(command(&["list", "work"]).output().unwrap());
    assert!(piped.stdout.is_empty());
    assert!(!piped.stderr.contains(&b'\x1b'));
}

#[test]
fn terminal_domain_and_root_selection_retry_and_cancel_with_one_completed_jump() {
    let w = Workspace::new();
    let work = work_fixture(&w);
    let mut shell = terminal_command(&w, Path::new("bash"));
    shell
        .args([
            "-c",
            r#"
            set -eu
            eval "$("$HOP_TEST_BINARY" --shell-init)"
            start="$PWD"
            if hop w; then exit 12; fi
            test "$PWD" = "$start"
            hop
            test "$PWD" = "$HOP_TEST_ROOT"
            if hop -f -c; then exit 13; fi
            test "$PWD" = "$HOP_TEST_ROOT"
            if hop; then exit 14; fi
            test "$PWD" = "$HOP_TEST_ROOT"
        "#,
        ])
        .env("HOP_TEST_BINARY", env!("CARGO_BIN_EXE_hop"))
        .env("HOP_TEST_ROOT", &work);
    let mut terminal = Terminal::start(shell);
    let prompt = "\x1b[94m>\x1b[0m \x1b[1mjump to\x1b[0m \x1b[2m<sector><position>\x1b[0m: ";
    terminal.expect("Projects (work)");
    terminal.expect(prompt);
    terminal.send(b"\x1b");
    terminal.expect("Domains");
    terminal.expect("choose domain");
    terminal.expect("<p|w|pa|wa>");
    terminal.send(b"2\r");
    terminal.expect("\x1b[31mUnknown domain");
    terminal.expect("choose domain");
    terminal.expect("<p|w|pa|wa>");
    terminal.send(b"p\r");
    terminal.expect("\x1b[31mNo available destinations in this domain");
    terminal.expect("choose domain");
    terminal.expect("<p|w|pa|wa>");
    terminal.send(b"w\r");
    terminal.expect("Projects (work)");
    terminal.expect(prompt);
    terminal.send(b"a99\r");
    terminal.expect("\x1b[31mNo such project");
    terminal.expect(prompt);

    let offline = w.0.join("unmounted");
    fs::rename(&work, &offline).unwrap();
    terminal.send(b"a0\r");
    terminal.expect("\x1b[31mSection root is unavailable");
    fs::rename(&offline, &work).unwrap();
    terminal.expect(prompt);
    terminal.send(b"a 0\r");
    terminal.expect("Domains");
    terminal.expect("choose domain");
    terminal.expect("<p|w|pa|wa>");
    terminal.send(b"work\r");
    terminal.expect("Frequent projects (work)");
    terminal.expect("\x1b[94m>\x1b[0m \x1b[1mcopy\x1b[0m \x1b[2m<position>\x1b[0m: ");
    terminal.send(b"\x1b");
    terminal.expect("Domains");
    terminal.expect("choose domain");
    terminal.expect("<p|w|pa|wa>");
    terminal.send(b"\x1b");

    let (status, output) = terminal.finish();
    assert!(status.success(), "{status}: {output:?}");
    let stats = String::from_utf8(ok(w.run(&["stats"])).stderr).unwrap();
    assert!(stats.contains("Total successful jumps: 1"), "{stats}");
    assert!(stats.contains("default, selected: 1 searches"), "{stats}");
    assert!(stats.contains("default, canceled: 2 searches"), "{stats}");
}

#[test]
fn uninitialized_shell_gets_a_runnable_activation_for_the_running_binary() {
    let w = Workspace::new();
    let work = work_fixture(&w);
    let binary = w.0.join("owner's dev bin/hop");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    install_test_binary(&binary);
    let mut command = terminal_command(&w, &binary);
    command.args(["w", "a0"]);
    let (status, output) = Terminal::start(command).finish();
    assert_eq!(status.code(), Some(1), "{output:?}");
    assert!(
        output.contains(&format!("Selected: {}", work.display())),
        "{output:?}"
    );
    let activation = output
        .lines()
        .find(|line| line.starts_with("eval "))
        .unwrap();
    let jump = w
        .command(Path::new("bash"))
        .args([
            "-c",
            r#"set -eu; eval "$HOP_TEST_ACTIVATION"; hop w/a0; printf '%s\n' "$PWD""#,
        ])
        .env("HOP_TEST_ACTIVATION", activation)
        .output()
        .unwrap();
    assert_eq!(Path::new(&stdout(jump)), work);
}

#[test]
fn a_cached_newer_release_is_announced_once_per_human_run() {
    let w = Workspace::new();
    work_fixture(&w);
    let home = w.0.join(".hop");
    let cache = home.join("update-check.toml");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let fresh = format!("checked = {now}\nlatest = \"v99.0.0\"\n");
    fs::write(&cache, &fresh).unwrap();
    let current = concat!("v", env!("CARGO_PKG_VERSION"));
    let notice = format!("Hop v99.0.0 is available (installed {current}). Run hop update.");
    let run = |program: &Path, args: &[&str], disable: bool| {
        let mut command = terminal_command(&w, program);
        command
            .env_remove("HOP_NO_UPDATE_CHECK")
            .env("NO_COLOR", "1")
            .args(args);
        if disable {
            command.env("HOP_NO_UPDATE_CHECK", "1");
        }
        let (status, output) = Terminal::start(command).finish();
        (status, output)
    };
    let binary = Path::new(env!("CARGO_BIN_EXE_hop"));

    // The notice is the first line, followed by an empty line and the usual output.
    let (status, output) = run(binary, &["list", "w"], false);
    assert!(status.success(), "{output:?}");
    let mut lines = output.lines();
    assert_eq!(lines.next(), Some(&*format!("  ↑ {notice}")), "{output:?}");
    assert_eq!(lines.next(), Some(""), "{output:?}");
    assert!(output.contains("Projects (work)"), "{output:?}");
    assert_eq!(output.matches("is available").count(), 1, "{output:?}");
    // A fresh cache starts no refresh.
    assert_eq!(fs::read_to_string(&cache).unwrap(), fresh);

    // Machine output, opt-out, piped stderr and an older cached release stay quiet.
    for (args, disable) in [
        (&["path", "alpha"][..], false),
        (&["list", "--json"], false),
        (&["list", "w"], true),
    ] {
        let (status, output) = run(binary, args, disable);
        assert!(status.success(), "{args:?}: {output:?}");
        assert!(!output.contains("is available"), "{args:?}: {output:?}");
    }
    let mut piped = w.command(binary);
    piped.env_remove("HOP_NO_UPDATE_CHECK").args(["list", "w"]);
    let piped = ok(piped.output().unwrap());
    assert!(!String::from_utf8_lossy(&piped.stderr).contains("is available"));
    fs::write(&cache, format!("checked = {now}\nlatest = \"v0.0.1\"\n")).unwrap();
    let (_, output) = run(binary, &["list", "w"], false);
    assert!(!output.contains("is available"), "{output:?}");

    // A Homebrew binary points to brew.
    fs::write(&cache, &fresh).unwrap();
    let cellar = w.0.join("brew/Cellar/hop/1.0.0/bin");
    fs::create_dir_all(&cellar).unwrap();
    install_test_binary(&cellar.join("hop"));
    let (_, output) = run(&cellar.join("hop"), &["list", "w"], false);
    assert!(output.contains("Run brew upgrade hop."), "{output:?}");

    // A stale cache is claimed at once and refreshed in the background.
    // Without curl or wget on PATH the refresh fails and keeps the cached answer.
    fs::write(&cache, "checked = 1\nlatest = \"v99.0.0\"\n").unwrap();
    let mut command = terminal_command(&w, binary);
    command
        .env_remove("HOP_NO_UPDATE_CHECK")
        .env("NO_COLOR", "1")
        .env("PATH", w.0.join("no-tools"))
        .args(["list", "w"]);
    let (status, output) = Terminal::start(command).finish();
    assert!(status.success() && output.contains(&notice), "{output:?}");
    let claimed = fs::read_to_string(&cache).unwrap();
    let checked: u64 = claimed
        .lines()
        .find_map(|line| line.strip_prefix("checked = "))
        .unwrap()
        .parse()
        .unwrap();
    assert!(checked >= now, "{claimed}");
    assert!(claimed.contains("latest = \"v99.0.0\""), "{claimed}");
}
