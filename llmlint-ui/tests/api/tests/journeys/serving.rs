//! The program: where it serves, whom it answers, and what it reads.

use std::process::Command;

use llmlint_ui::LlmlintApi;

use crate::support::*;

#[test]
fn the_address_is_its_flags_then_its_variables_and_one_line_says_it() {
    let machine = Machine::recorded();
    let serve = |more: &dyn Fn(&mut Command)| {
        let mut command = machine.command(built("llmlint-ui"));
        command
            .args(["serve", "--no-discovery", "--dir"])
            .arg(machine.at("history"));
        more(&mut command);
        command
    };
    let by_variable = |command: &mut Command| {
        command.env("LLMLINT_UI_BIND", "localhost:0");
    };
    let help = machine.command(built("llmlint-ui")).arg("--help").output();
    let help = String::from_utf8(help.unwrap().stdout).unwrap();
    assert!(help.contains("Exit codes:"), "{help}");
    let named = Served::start(serve(&by_variable));
    assert_eq!(named.api().get("/runs").status, 200);
    let flagged = Served::start(serve(&|command| {
        command
            .env("LLMLINT_UI_BIND", "no address")
            .args(["--bind", "127.0.0.1:0"]);
    }));
    assert!(flagged.address.starts_with("127.0.0.1:"));
    assert_eq!(flagged.api().get("/runs").status, 200);

    // One that is taken, there is not, or is none, is said with what to do.
    let refused = |bind: &str, by_variable: bool| {
        let mut command = serve(&|_| ());
        match by_variable {
            true => command.env("LLMLINT_UI_BIND", bind),
            false => command.args(["--bind", bind]),
        };
        let out = command.output().unwrap();
        assert_eq!(
            (out.status.code(), out.stdout.len()),
            (Some(2), 0),
            "{bind}"
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    for bind in [&*flagged.address, "256.0.0.1:1"] {
        let words = refused(bind, false);
        assert!(
            words.contains(&format!("cannot serve on {bind}")),
            "{words}"
        );
        assert!(words.contains("--bind"), "{words}");
    }
    for bind in [
        "nowhere",
        ":1",
        "127.0.0.1:70000",
        "::1:80",
        "[127.0.0.1]:80",
        "a host:80",
        "a..b:80",
    ] {
        for by_variable in [false, true] {
            let words = refused(bind, by_variable);
            let named = if by_variable {
                "LLMLINT_UI_BIND"
            } else {
                "--bind"
            };
            assert!(words.contains(named), "{words}");
            assert!(words.contains("such as 127.0.0.1:8474"), "{words}");
        }
    }
}

#[test]
fn only_the_address_it_serves_is_answered_and_a_page_can_be_put_in_no_other() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    let port = served.address.rsplit_once(':').unwrap().1;
    let host = |host: &str| served.api().send("GET", "/runs", &[("Host", host)], "");
    for own in [served.address.clone(), format!("localhost:{port}")] {
        assert_eq!(host(&own).status, 200, "{own}");
    }
    let foreign = [
        "evil.example".to_string(),
        format!("evil.example:{port}"),
        format!("127.0.0.2:{port}"),
        "127.0.0.1".to_string(),
        "localhost:1".to_string(),
        "a b".to_string(),
        String::new(),
    ];
    for foreign in foreign {
        host(&foreign).refused(421, "foreign-host");
        let page = served.at("").send("GET", "/", &[("Host", &foreign)], "");
        page.refused(421, "foreign-host");
    }
    let headers = served.api().get("/runs").headers;
    assert!(headers["content-security-policy"].contains("frame-ancestors 'none'"));
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(!headers.contains_key("access-control-allow-origin"));
    let other = served.at("").send("POST", "/", &[], "");
    other.refused(405, "bad-method");
    assert_eq!(served.at("").get("/no-such-file.js").status, 404);

    // Every address of the host, by any of its numbers and by no name but its own.
    let wide = machine.serve(|command| {
        command.args(["--no-discovery", "--bind", "0.0.0.0:0"]);
    });
    let port = wide.address.rsplit_once(':').unwrap().1.to_string();
    let wide = Client {
        address: format!("127.0.0.1:{port}"),
        path: "/api".to_string(),
    };
    assert_eq!(wide.get("/runs").status, 200);
    let named = format!("evil.example:{port}");
    wide.send("GET", "/runs", &[("Host", &named)], "")
        .refused(421, "foreign-host");
}

#[test]
fn an_ipv6_address_is_served_and_answers_to_its_own_number_alone() {
    let machine = Machine::recorded();
    let served = machine.serve(|command| {
        command.args(["--no-discovery", "--bind", "[::1]:0"]);
    });
    let port = served.address.strip_prefix("[::1]:").unwrap();
    assert_eq!(served.api().get("/runs").document()["total"], 4);
    for foreign in [format!("[::2]:{port}"), format!("evil.example:{port}")] {
        let answer = served.api().send("GET", "/runs", &[("Host", &foreign)], "");
        answer.refused(421, "foreign-host");
    }
}

#[test]
fn the_history_directory_is_the_flags_then_the_environments_then_the_user_level_configs() {
    let machine = Machine::recorded();
    let total = |more: &dyn Fn(&mut Command)| {
        let served = machine.serve_bare(|command| {
            command.args(["--no-discovery", "--no-llmlint-test"]);
            more(command);
        });
        served.api().get("/runs").document()["total"].clone()
    };
    assert_eq!(total(&|_| ()), 0, "the default place holds none");
    let config = format!(
        "history:\n  dir: {}\n",
        serde_json::json!(machine.at("history"))
    );
    std::fs::write(machine.at("home/.llmlint.yml"), config).unwrap();
    assert_eq!(total(&|_| ()), 4);
    // No repository's own config has a say, wherever the server is started.
    let project = machine.at("shop/llmlint.yml");
    let own = std::fs::read_to_string(&project).unwrap();
    let elsewhere = serde_json::json!(machine.at("elsewhere"));
    std::fs::write(&project, format!("{own}history:\n  dir: {elsewhere}\n")).unwrap();
    let from_shop = |command: &mut Command| {
        command.current_dir(machine.at("shop"));
    };
    assert_eq!(total(&from_shop), 4);
    let empty = |command: &mut Command| {
        command.env("LLMLINT_HISTORY_DIR", machine.at("empty"));
    };
    assert_eq!(total(&empty), 0);
    let flagged = |command: &mut Command| {
        empty(command);
        command.arg("--dir").arg(machine.at("history"));
    };
    assert_eq!(total(&flagged), 4);

    let api = LlmlintApi::builder().directory(machine.at("history"));
    let mounted = Mounted::new(api.discovery(Vec::new()).build().unwrap());
    assert_eq!(mounted.api.directory(), machine.at("history"));
    assert_eq!(mounted.client.get("/runs").document()["total"], 4);
    let host = Client {
        path: String::new(),
        ..mounted.client.clone()
    };
    assert_eq!(
        host.get("/").body,
        "another product",
        "its own routes are as they were"
    );
    let words = mounted.client.get("/nobody").refused(404, "not-found");
    assert!(words.contains("/nobody"), "{words}");
}

#[test]
fn a_config_of_a_repository_below_home_is_never_read_for_the_history_directory() {
    let machine = Machine::recorded();
    keep_a_repository_below_home(&machine);
    let served = |more: &dyn Fn(&mut Command)| {
        let served = machine.serve_bare(|command| {
            command.args(["--no-discovery", "--no-llmlint-test"]);
            more(command);
        });
        served.api().get("/runs").document()["total"].clone()
    };

    let platform = machine.at("home/data");
    let copied = platform.join("llmlint/history");
    copy_folder(&machine.at("history"), &copied);
    let by_platform = |command: &mut Command| {
        command.env("XDG_DATA_HOME", &platform);
    };
    assert_eq!(served(&by_platform), 4, "the platform's place");

    let user_level = machine.at("home/.llmlint.yml");
    let empty = serde_json::json!(machine.at("empty"));
    // Whatever else is wrong in it is for the program that reads that.
    let mistaken = format!("rules: 3\nhistory:\n  max_runs: few\n  dir: {empty}\n");
    std::fs::write(&user_level, mistaken).unwrap();
    assert_eq!(served(&by_platform), 0, "the user-level config's");

    // One whose folder cannot be read is refused where it is asked, and not read beside the
    // variable.
    let unreadable: [&[u8]; 3] = [
        b"history:\n  dir: [\n",
        b"history:\n  dir: [a]\n",
        b"history:\n  dir: \xff\n",
    ];
    // An address already taken, so that one wrongly read ends too, for another reason.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = listener.local_addr().unwrap().to_string();
    for config in unreadable {
        std::fs::write(&user_level, config).unwrap();
        let mut asked = machine.command(built("llmlint-ui"));
        let asked = asked.args(["serve", "--no-discovery", "--bind", &taken]);
        let refused = asked.output().unwrap();
        let words = String::from_utf8_lossy(&refused.stderr);
        assert_eq!(refused.status.code(), Some(2), "{words}");
        assert!(words.contains(".llmlint.yml"), "{words}");
    }
    let by_variable = |command: &mut Command| {
        command.env("LLMLINT_HISTORY_DIR", machine.at("history"));
    };
    assert_eq!(served(&by_variable), 4, "the variable's");
}

/// A repository in the home folder whose own config names another `history.dir`.
fn keep_a_repository_below_home(machine: &Machine) -> std::path::PathBuf {
    let nested = serde_json::json!(machine.at("elsewhere"));
    // Refused by whatever reads it, as no config but the user-level one may name plugins.
    let config = format!("version: 1\nhistory:\n  dir: {nested}\n  discovery: []\nrules: []\n");
    let repository = machine.at("home/code/shop");
    std::fs::create_dir_all(repository.join(".git")).unwrap();
    std::fs::write(repository.join("llmlint.yml"), config).unwrap();
    repository
}

/// Linux alone says which folders a program lists; what it lists is no different elsewhere.
#[cfg(target_os = "linux")]
#[test]
fn no_folder_of_home_is_listed_for_the_history_directory_and_the_user_levels_plugin_is_loaded() {
    let machine = Machine::recorded();
    let repository = keep_a_repository_below_home(&machine);
    let user_level = |dir: Option<&str>| {
        let mut history = serde_json::json!({"discovery": [plugin("by-config", &[])]});
        if let Some(dir) = dir {
            history["dir"] = serde_json::json!(machine.at(dir));
        }
        // JSON is YAML too.
        let config = serde_json::json!({"history": history}).to_string();
        std::fs::write(machine.at("home/.llmlint.yml"), config).unwrap();
    };
    let serve = |variable: Option<&str>| {
        let served = machine.serve_bare(|command| {
            command.arg("--no-llmlint-test");
            // A person starts it anywhere, and its place is not in the way here.
            command.current_dir(machine.at("shop"));
            command.env("XDG_DATA_HOME", machine.at("data"));
            if let Some(dir) = variable {
                command.env("LLMLINT_HISTORY_DIR", machine.at(dir));
            }
        });
        let document = served.api().get("/runs").document();
        assert_eq!(document["discovery"][1]["name"], "by-config");
    };

    let mut listed = FoldersListed::below(&machine.at("home"));
    user_level(None);
    serve(None);
    assert_eq!(listed.since(), Vec::<std::path::PathBuf>::new(), "platform");
    user_level(Some("history"));
    serve(None);
    assert_eq!(listed.since(), Vec::<std::path::PathBuf>::new(), "config");
    serve(Some("empty"));
    assert_eq!(listed.since(), Vec::<std::path::PathBuf>::new(), "variable");

    std::fs::read_dir(&repository).unwrap();
    assert_eq!(listed.since(), [repository], "one listed is noticed");
}

fn copy_folder(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &to),
            false => drop(std::fs::copy(entry.path(), to).unwrap()),
        }
    }
}

/// `apps/explorer-e2e/scale.ts` reads the time of each tool by these names.
#[test]
fn an_answer_says_how_long_it_took_and_whose_time_that_was() {
    let machine = Machine::recorded();
    let served = machine.serve(alone);
    for (route, by) in [
        ("/runs", "llmlint"),
        ("/tests", "llmlint-test"),
        ("/tests/cases", "llmlint-test"),
    ] {
        let answer = served.api().get(route);
        let timing = answer.headers.get("server-timing").unwrap();
        let (name, took) = timing.split_once(";dur=").unwrap();
        assert_eq!(name, by, "{route}: {timing}");
        assert!(took.parse::<f64>().unwrap() > 0.0, "{route}: {timing}");
    }
}
