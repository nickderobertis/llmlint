//! The made-up machine (`tests/recorded`), the built programs over it, and a client.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;

const EXE: &str = std::env::consts::EXE_SUFFIX;

pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().nth(3).unwrap().to_path_buf()
}

/// A program the `build` targets this suite waits for made.
pub fn built(name: &str) -> PathBuf {
    let bin = match std::env::var_os("LLMLINT_E2E_BIN_DIR") {
        // A coverage run measures llmlint-ui and the stand-in alone, in their own folder.
        Some(dir) if !name.starts_with("llmlint-ui") => PathBuf::from(dir),
        _ => {
            let exe = std::env::current_exe().unwrap();
            exe.ancestors().nth(2).unwrap().to_path_buf()
        }
    }
    .join(format!("{name}{EXE}"));
    assert!(
        bin.is_file(),
        "{} is not built: run `bash scripts/nx run llmlint-ui-api:test`",
        bin.display()
    );
    bin
}

/// A release `just bootstrap` installs, at the justfile's pin `recipe`.
pub fn released(name: &str, recipe: &str) -> PathBuf {
    let justfile = fs::read_to_string(root().join("justfile")).unwrap();
    let pin = justfile
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{recipe} := ")))
        .unwrap_or_else(|| panic!("the justfile pins no {recipe}"))
        .trim_matches('"')
        .to_string();
    let venv = root().join(format!(".dev/{name}-cli-{pin}"));
    let (folder, end) = if cfg!(windows) {
        ("Scripts", ".exe")
    } else {
        ("bin", "")
    };
    let bin = venv.join(folder).join(format!("{name}{end}"));
    assert!(
        bin.is_file(),
        "{} is missing: run `just bootstrap`",
        bin.display()
    );
    bin
}

pub fn onevcs() -> PathBuf {
    released("onevcs", "onevcs-cli-version")
}

/// The variable the llmlint behind llmlint-test finds oneharness by.
const ONEHARNESS_BIN: &str = "LLMLINT_ONEHARNESS_BIN";

/// The oneharness that reads the recorded conversations.
fn oneharness() -> PathBuf {
    released("oneharness", "oneharness-cli-report-version")
}

fn bun() -> &'static str {
    static BUN: OnceLock<String> = OnceLock::new();
    BUN.get_or_init(|| {
        let mut bun = Command::new("bun");
        let out = bun.args(["-e", "console.log(process.execPath)"]).output();
        let out = out.expect("bun is on PATH, as .tool-versions pins it");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    })
}

/// One made-up machine with its recorded history.
pub struct Machine {
    _held: TempDir,
    root: PathBuf,
    /// What `record.mjs` said is where.
    pub about: Value,
}

impl Machine {
    pub fn recorded() -> Machine {
        let held = tempfile::tempdir().unwrap();
        let root = held.path().join("machine");
        let out = Command::new(bun())
            .arg(self::root().join("llmlint-ui/tests/recorded/record.mjs"))
            .arg(&root)
            .arg(built("llmlint").parent().unwrap())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let about: Value = serde_json::from_slice(&out.stdout).unwrap();
        let root = PathBuf::from(about["root"].as_str().unwrap());
        Machine {
            _held: held,
            root,
            about,
        }
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    pub fn run_id(&self, name: &str) -> &str {
        self.about["runs"][name].as_str().unwrap()
    }

    pub fn suite_id(&self, name: &str) -> &str {
        self.about["suite_runs"][name].as_str().unwrap()
    }

    /// `program` with this machine's home and nothing else that steers it.
    pub fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut command = Command::new(program.as_ref());
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy();
            let steers = ["LLMLINT", "ONEHARNESS", "GIT_", "XDG_"];
            if steers.iter().any(|s| name.starts_with(s)) && name != "LLVM_PROFILE_FILE" {
                command.env_remove(&*name);
            }
        }
        let home = self.at("home");
        command
            .current_dir(&home)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            // A folder of its own, first where a program is looked for by name.
            .env("PATH", self.path())
            .env(ONEHARNESS_BIN, oneharness());
        command
    }

    /// The caller's `PATH` behind this machine's `bin`, without an onevcs, llmlint or
    /// llmlint-test of the host's own.
    fn path(&self) -> std::ffi::OsString {
        let bin = self.at("bin");
        fs::create_dir_all(&bin).unwrap();
        let programs = ["onevcs", "llmlint", "llmlint-test"].map(|name| format!("{name}{EXE}"));
        let rest = std::env::var_os("PATH").unwrap_or_default();
        let rest = std::env::split_paths(&rest)
            .filter(|folder| !programs.iter().any(|name| folder.join(name).is_file()));
        std::env::join_paths(std::iter::once(bin).chain(rest)).unwrap()
    }

    /// A stand-in at `path`, being what `being` says.
    pub fn stand_in(&self, path: &str, being: Value) -> StandIn {
        let program = self.at(&format!("{path}{EXE}"));
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::copy(built("llmlint-ui-stand-in"), &program).unwrap();
        // macOS and Windows give a copy its source's date; a program put here anew has its own.
        let placed = fs::File::options().write(true).open(&program).unwrap();
        placed.set_modified(SystemTime::now()).unwrap();
        let stand_in = StandIn { program };
        stand_in.be(being);
        stand_in
    }

    /// What `llmlint history ...` prints as JSON.
    pub fn llmlint(&self, args: &[&str]) -> Value {
        let mut command = self.command(built("llmlint"));
        // The links of the command line come from the onevcs on PATH.
        let folder = onevcs().parent().unwrap().to_path_buf();
        let path = std::env::split_paths(&self.path()).collect::<Vec<_>>();
        let path = std::env::join_paths(std::iter::once(folder).chain(path)).unwrap();
        let out = command
            .env("PATH", path)
            .arg("history")
            .args(args)
            .args(["--format", "json", "--dir"])
            .arg(self.at("history"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// What `llmlint-test history ...` prints as JSON.
    pub fn llmlint_test(&self, args: &[&str]) -> String {
        let mut command = self.command(built("llmlint-test"));
        command.arg("history").args(args).args(["--format", "json"]);
        for set in self.test_settings() {
            command.args(["--set", &set]);
        }
        let out = command.output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    /// What llmlint-test is asked with here.
    pub fn test_settings(&self) -> [String; 2] {
        [
            format!("history.dir={}", self.at("suites").display()),
            format!("llmlint.bin={}", built("llmlint").display()),
        ]
    }

    /// `llmlint-ui serve` over this machine's histories, `more` added.
    pub fn serve(&self, more: impl FnOnce(&mut Command)) -> Served {
        self.serve_bare(|command| {
            command.arg("--dir").arg(self.at("history"));
            command.arg("--onevcs").arg(onevcs());
            command.arg("--llmlint-test").arg(built("llmlint-test"));
            for set in self.test_settings() {
                command.args(["--llmlint-test-set", &set]);
            }
            more(command);
        })
    }

    /// `llmlint-ui serve`, told only what `more` adds.
    pub fn serve_bare(&self, more: impl FnOnce(&mut Command)) -> Served {
        let mut command = self.command(built("llmlint-ui"));
        command.arg("serve").env("LLMLINT_UI_BIND", "127.0.0.1:0");
        more(&mut command);
        Served::start(command)
    }
}

/// Over this machine's own history, with no plugin asked.
pub fn alone(command: &mut Command) {
    command.arg("--no-discovery");
}

/// A program made to be what a test says.
pub struct StandIn {
    pub program: PathBuf,
}

impl StandIn {
    pub fn be(&self, being: Value) {
        fs::write(self.beside("json"), being.to_string()).unwrap();
    }

    fn beside(&self, end: &str) -> PathBuf {
        PathBuf::from(format!("{}.{end}", self.program.display()))
    }

    /// The arguments and process of each start so far.
    pub fn starts(&self) -> Vec<Value> {
        let log = fs::read_to_string(self.beside("log")).unwrap_or_default();
        log.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// How often it was started with `first` as its first argument.
    pub fn started(&self, first: &str) -> usize {
        let starts = self.starts();
        starts
            .iter()
            .filter(|start| start["arguments"][0] == first)
            .count()
    }
}

/// A running server, ended when dropped.
pub struct Served {
    child: Child,
    pub address: String,
}

impl Served {
    pub fn start(mut command: Command) -> Served {
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line
            .trim()
            .strip_prefix("llmlint-ui: http://")
            .and_then(|rest| rest.strip_suffix('/'))
            .unwrap_or_else(|| panic!("it printed {line:?} for its address"))
            .to_string();
        Served { child, address }
    }

    pub fn api(&self) -> Client {
        Client {
            address: self.address.clone(),
            path: "/api".to_string(),
        }
    }

    pub fn at(&self, path: &str) -> Client {
        Client {
            address: self.address.clone(),
            path: path.to_string(),
        }
    }

    /// Ask it to end as a person does, and wait until it has.
    #[cfg(unix)]
    pub fn interrupt(mut self) -> std::process::ExitStatus {
        let pid = self.child.id().to_string();
        assert!(Command::new("kill")
            .args(["-INT", &pid])
            .status()
            .unwrap()
            .success());
        self.child.wait().unwrap()
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        // A signal it handles, so that a measured run keeps its record.
        #[cfg(unix)]
        {
            let pid = self.child.id().to_string();
            let _ = Command::new("kill").args(["-TERM", &pid]).status();
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What a request came back with.
#[derive(Debug, Clone)]
pub struct Answer {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("no JSON: {self:?}"))
    }

    pub fn links(&self) -> &str {
        self.headers.get("llmlint-links").map_or("", String::as_str)
    }

    /// The document of an answer that has one.
    pub fn document(&self) -> Value {
        assert_eq!(self.status, 200, "{self:?}");
        self.json()
    }

    /// Hold it to a refusal of this kind; its words.
    pub fn refused(&self, status: u16, code: &str) -> String {
        let body = self.json();
        assert_eq!(
            (self.status, &body["error"]["code"]),
            (status, &json!(code)),
            "{self:?}"
        );
        assert_eq!(body.as_object().unwrap().len(), 1, "{self:?}");
        let message = body["error"]["message"].as_str().unwrap();
        assert!(!message.is_empty(), "{self:?}");
        message.to_string()
    }
}

/// Asks the routes under one path of a server.
#[derive(Clone)]
pub struct Client {
    pub address: String,
    pub path: String,
}

impl Client {
    pub fn get(&self, route: &str) -> Answer {
        self.send("GET", route, &[], "")
    }

    /// The route `route` with `parameters`, each written as a browser writes it.
    pub fn ask(&self, route: &str, parameters: &[(&str, &str)]) -> Answer {
        let encode = |text: &str| {
            let byte = |b: u8| match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                    (b as char).to_string()
                }
                b => format!("%{b:02X}"),
            };
            text.bytes().map(byte).collect::<String>()
        };
        let query: Vec<String> = parameters
            .iter()
            .map(|(name, value)| format!("{name}={}", encode(value)))
            .collect();
        self.get(&format!("{route}?{}", query.join("&")))
    }

    pub fn post(&self, route: &str, body: &Value, headers: &[(&str, &str)]) -> Answer {
        let headers = [&[("Content-Type", "application/json")], headers].concat();
        self.send("POST", route, &headers, &body.to_string())
    }

    /// With a `Host` of its own unless one is given; one given empty is not sent at all.
    pub fn send(&self, method: &str, route: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        let given = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
        let mut request = format!(
            "{method} {}{route} HTTP/1.1\r\nConnection: close\r\n",
            self.path
        );
        if !given("host") {
            request += &format!("Host: {}\r\n", self.address);
        }
        let sent =
            |(name, value): &&(&str, &str)| !name.eq_ignore_ascii_case("host") || !value.is_empty();
        for (name, value) in headers.iter().filter(sent) {
            request += &format!("{name}: {value}\r\n");
        }
        request += &format!("Content-Length: {}\r\n\r\n{body}", body.len());
        stream.write_all(request.as_bytes()).unwrap();
        let mut said = Vec::new();
        stream.read_to_end(&mut said).unwrap();
        let said = String::from_utf8(said).unwrap();
        let (head, body) = said.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let status = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let headers = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
            .collect();
        Answer {
            status,
            headers,
            body: body.to_string(),
        }
    }
}

/// Wait until `there` gives something.
pub fn until<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let give_up = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = there() {
            return found;
        }
        assert!(Instant::now() < give_up, "{what} never came");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Whether it runs; one that ended and nobody has taken note of does not.
pub fn is_running(pid: &Value) -> bool {
    let pid = pid.to_string();
    let mut command = if cfg!(windows) {
        let mut command = Command::new("tasklist");
        command.args(["/NH", "/FI", &format!("PID eq {pid}")]);
        command
    } else {
        let mut command = Command::new("ps");
        command.args(["-o", "stat=", "-p", &pid]);
        command
    };
    let said = String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned();
    match cfg!(windows) {
        true => said.contains(&pid),
        false => !said.trim().is_empty() && !said.trim().starts_with('Z'),
    }
}

/// Wait until none of `processes` runs.
pub fn all_end(processes: &[Value]) {
    for process in processes {
        until("its end", || (!is_running(process)).then_some(()));
    }
}

/// An entry registering llmlint's test plugin, told `options`.
pub fn plugin(name: &str, options: &[&str]) -> Value {
    entry(name, "tests/discovery-plugin", options)
}

/// An entry registering llmlint-test's.
pub fn test_plugin(name: &str, options: &[&str]) -> Value {
    entry(name, "llmlint-test/tests/discovery-plugin", options)
}

fn entry(name: &str, folder: &str, options: &[&str]) -> Value {
    let folder = root().join(folder);
    let program = folder.join("plugin.mjs").display().to_string();
    let documents = folder.join("documents").display().to_string();
    let command = [&[bun(), &program, &documents], options].concat();
    json!({"name": name, "command": command, "env": ["PATH"]})
}

/// The router of `api`, mounted under a path of another server that has routes of its own.
pub struct Mounted {
    _runtime: tokio::runtime::Runtime,
    pub api: llmlint_ui::LlmlintApi,
    pub client: Client,
}

impl Mounted {
    pub fn new(api: llmlint_ui::LlmlintApi) -> Mounted {
        // The llmlint-test it starts has this process's environment, as in any product's
        // server, and a machine need not have a oneharness on PATH.
        std::env::set_var(ONEHARNESS_BIN, oneharness());
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let app = axum::Router::new()
            .route("/", axum::routing::get(|| async { "another product" }))
            .nest("/quality/llmlint", api.router());
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let address = listener.local_addr().unwrap().to_string();
        runtime.spawn(async move { axum::serve(listener, app).await });
        Mounted {
            _runtime: runtime,
            api,
            client: Client {
                address,
                path: "/quality/llmlint".to_string(),
            },
        }
    }

    pub fn wait<T>(&self, asked: impl std::future::Future<Output = T>) -> T {
        self._runtime.block_on(asked)
    }
}

/// The folders any program lists, of those there when it began to look.
#[cfg(target_os = "linux")]
pub struct FoldersListed {
    events: std::os::fd::OwnedFd,
    folders: BTreeMap<i32, PathBuf>,
}

#[cfg(target_os = "linux")]
impl FoldersListed {
    /// `home` and every folder below it.
    pub fn below(home: &Path) -> FoldersListed {
        use rustix::fs::inotify::{add_watch, init, CreateFlags, WatchFlags};
        let mut all = vec![home.to_path_buf()];
        let mut next = 0;
        while let Some(folder) = all.get(next) {
            let entries = fs::read_dir(folder).unwrap().map(Result::unwrap);
            let below = entries.filter(|entry| entry.file_type().unwrap().is_dir());
            let below: Vec<_> = below.map(|entry| entry.path()).collect();
            all.extend(below);
            next += 1;
        }
        let events = init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).unwrap();
        let watch = |folder: &PathBuf| add_watch(&events, folder, WatchFlags::OPEN).unwrap();
        let folders = all.into_iter().map(|folder| (watch(&folder), folder));
        let folders = folders.collect();
        FoldersListed { events, folders }
    }

    /// Those listed since it was last asked.
    pub fn since(&mut self) -> Vec<PathBuf> {
        use rustix::fs::inotify::{ReadFlags, Reader};
        let mut room = [std::mem::MaybeUninit::uninit(); 4096];
        let mut events = Reader::new(&self.events, &mut room);
        let mut listed = Vec::new();
        loop {
            match events.next() {
                // A named one is of a file or folder inside, which has a watch of its own.
                Ok(event) if event.file_name().is_none() => {
                    assert!(event.events().contains(ReadFlags::ISDIR), "{event:?}");
                    listed.push(self.folders[&event.wd()].clone());
                }
                Ok(_) => (),
                Err(rustix::io::Errno::WOULDBLOCK) => return listed,
                Err(error) => panic!("{error}"),
            }
        }
    }
}
