//! A plugin's host failing for a moment, for good, or while a cached copy
//! stands in: which downloads are tried again, when, and what the user is told.
//! Every journey drives the real binary against a real localhost server that
//! keeps the time of each request it receives and each answer it gives.

// llmlint: ignore-file[e2e_not_mocked] the stand-in oneharness is this suite's double for the oneharness subprocess, the one genuinely external boundary (AGENTS.md); the journeys drive the real freshly built llmlint binary, which downloads from a real local server

use std::net::TcpStream;
use std::process::Output;
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;

use super::*;

/// What an [`Origin`] does when its script has run out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Afterwards {
    RepeatLastReply,
    StopListening,
}

/// One request as the server saw it. `answered` is taken just before the reply is
/// written, so a client that waits from the reply on never seems to wait less.
#[derive(Clone, Copy)]
struct Exchange {
    arrived: Instant,
    answered: Instant,
}

/// A localhost server that writes one scripted reply per connection, byte for
/// byte, and then closes it; an empty reply closes it without an answer.
struct Origin {
    url: String,
    exchanges: Arc<Mutex<Vec<Exchange>>>,
    thread: JoinHandle<()>,
}

impl Origin {
    fn start(replies: Vec<String>, afterwards: Afterwards) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/rules.yml", listener.local_addr().unwrap());
        let exchanges = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&exchanges);
        let answer = move |mut stream: TcpStream, reply: &str| {
            let arrived = Instant::now();
            let _ = stream.read(&mut [0u8; 2048]);
            seen.lock().unwrap().push(Exchange {
                arrived,
                answered: Instant::now(),
            });
            let _ = stream.write_all(reply.as_bytes());
        };
        let thread = thread::spawn(move || {
            for reply in &replies {
                answer(listener.accept().unwrap().0, reply);
            }
            if afterwards == Afterwards::RepeatLastReply {
                for stream in listener.incoming() {
                    answer(stream.unwrap(), replies.last().unwrap());
                }
            }
        });
        Origin {
            url,
            exchanges,
            thread,
        }
    }

    fn requests(&self) -> usize {
        self.exchanges.lock().unwrap().len()
    }

    /// The time from each answer to the request after it.
    fn waits(&self) -> Vec<Duration> {
        let exchanges = self.exchanges.lock().unwrap();
        exchanges
            .windows(2)
            .map(|pair| pair[1].arrived - pair[0].answered)
            .collect()
    }
}

fn refusal(status: u16, headers: &str) -> String {
    format!("HTTP/1.1 {status} Refused\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n")
}

fn served(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn document() -> String {
    served(&format!(
        "version: 1.2\nrules:\n  - {{ name: remote_rule, description: \"{RULE}\" }}\n"
    ))
}

fn project_using(origin: &Origin) -> Project {
    let p = Project::new();
    p.write(
        "llmlint.yml",
        &format!(
            "version: 1\nfiles:\n  include: [\"src/**\"]\nplugins:\n  - \"{}@1\"\n",
            origin.url
        ),
    );
    p.write("src/lib.rs", "// code\n");
    p
}

/// `lint -v`, which names every rule it judged, with its plugin cache in `cache`
/// and every entry of it stale.
fn lint_with_cache(p: &Project, cache: &str) -> Output {
    p.lint_v()
        .env("LLMLINT_CACHE_DIR", p.path().join(cache))
        .env("LLMLINT_PLUGIN_TTL", "0")
        .env("NO_PROXY", "*")
        .env("no_proxy", "*")
        .env("HTTP_PROXY", "")
        .env("http_proxy", "")
        .output()
        .unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The lines saying a download will be tried again.
fn retry_lines(out: &Output) -> Vec<String> {
    stderr(out)
        .lines()
        .filter(|line| line.contains("trying again in"))
        .map(str::to_string)
        .collect()
}

/// The server gives `failures` and then the document; llmlint is to wait at least
/// `waits` and to say `said` of each failure, then report exactly what a run whose
/// first download succeeds reports.
fn recovers(failures: Vec<String>, waits: &[u64], said: &str) {
    let failed = failures.len();
    let replies = failures.into_iter().chain([document()]).collect();
    let origin = Origin::start(replies, Afterwards::RepeatLastReply);
    let p = project_using(&origin);

    let out = lint_with_cache(&p, "cache");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(origin.requests(), failed + 1);
    let waited = origin.waits();
    for (at, wait) in waits.iter().enumerate() {
        assert!(
            waited[at] >= Duration::from_secs(*wait),
            "wait {at} was {:?}, not {wait}s",
            waited[at]
        );
    }
    let lines = retry_lines(&out);
    assert_eq!(lines.len(), waits.len(), "stderr: {}", stderr(&out));
    for (at, line) in lines.iter().enumerate() {
        for part in [
            origin.url.clone(),
            said.to_string(),
            format!("attempt {} of 5", at + 1),
            format!("trying again in {}s", waits[at]),
        ] {
            assert!(line.contains(&part), "no {part:?} in {line:?}");
        }
    }

    let first_time = lint_with_cache(&p, "another-cache");
    assert_eq!(origin.requests(), failed + 2);
    assert_eq!(retry_lines(&first_time), Vec::<String>::new());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("remote_rule"), "stdout: {stdout}");
    assert_eq!(stdout, String::from_utf8_lossy(&first_time.stdout));
}

#[test]
fn a_host_answering_503_twice_is_asked_a_third_time() {
    recovers(vec![refusal(503, ""); 2], &[1, 2], "HTTP status 503");
}

#[test]
fn a_host_answering_408_is_asked_again() {
    recovers(vec![refusal(408, "")], &[1], "HTTP status 408");
}

#[test]
fn a_host_answering_429_is_asked_again_when_it_says() {
    let busy = refusal(429, "Retry-After: 3\r\n");
    recovers(vec![busy], &[3], "HTTP status 429");
}

#[test]
fn a_host_naming_a_date_is_asked_again_no_sooner() {
    let until = httpdate::fmt_http_date(SystemTime::now() + Duration::from_secs(3));
    let busy = refusal(503, &format!("Retry-After: {until}\r\n"));
    let origin = Origin::start(vec![busy, document()], Afterwards::RepeatLastReply);
    let out = lint_with_cache(&project_using(&origin), "cache");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(retry_lines(&out).len(), 1, "stderr: {}", stderr(&out));
    let since = origin.exchanges.lock().unwrap()[1].arrived.elapsed();
    let asked_again = SystemTime::now() - since;
    let until = httpdate::parse_http_date(&until).unwrap();
    // The date is the wall clock's and the wait another clock's, and the two can drift
    // apart by milliseconds. Ignoring the date would be early by a second or more.
    let drift = Duration::from_millis(250);
    assert!(
        asked_again + drift >= until,
        "{asked_again:?} is before {until:?}"
    );
}

#[test]
fn a_host_asking_for_no_wait_is_asked_again_at_once() {
    let ready = refusal(503, "Retry-After: 0\r\n");
    recovers(vec![ready], &[0], "HTTP status 503");
}

#[test]
fn an_unreadable_retry_after_leaves_the_schedule_as_it_is() {
    let unreadable = refusal(503, "Retry-After: soon\r\n");
    recovers(vec![unreadable], &[1], "HTTP status 503");
}

#[test]
fn a_connection_closed_without_an_answer_is_tried_again() {
    recovers(vec![String::new()], &[1], "Peer disconnected");
}

#[test]
fn a_connection_closed_in_the_middle_of_the_body_is_tried_again() {
    let whole = document();
    let half = whole[..whole.len() - 20].to_string();
    recovers(vec![half], &[1], "reading response body");
}

/// Run against a server that answers every request with `reply`: the run fails,
/// naming the plugin, `status` and the attempts, one per request.
fn fails_for_good(reply: String, status: &str, attempts: usize) -> (Origin, Output) {
    let origin = Origin::start(vec![reply], Afterwards::RepeatLastReply);
    let p = project_using(&origin);
    let out = lint_with_cache(&p, "cache");
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert_eq!(origin.requests(), attempts, "stderr: {}", stderr(&out));
    assert_eq!(retry_lines(&out).len(), attempts - 1);
    let text = stderr(&out);
    let error = text.lines().last().unwrap();
    let count = format!("after {attempts} attempt");
    for part in [origin.url.as_str(), status, &count] {
        assert!(error.contains(part), "no {part:?} in {error:?}");
    }
    (origin, out)
}

/// The one journey that waits a whole outage out. It records the waits for the
/// `llmlint-plugin-outage-wait-seconds` budget (`budgets/plugin-outage.mjs`).
#[test]
fn a_host_that_stays_down_is_given_up_on_after_the_schedule_or_the_waiting_limit() {
    let telemetry = Path::new(env!("CARGO_MANIFEST_DIR")).join("telemetry/plugin-outage.json");
    // A run that fails must leave no earlier run's figures behind.
    let _ = fs::remove_file(&telemetry);

    let runs = [
        ("no-retry-after", "", vec![1, 2, 4, 8]),
        // A third wait of ten seconds would end past the thirty llmlint waits,
        // as each wait really takes a little longer than asked.
        ("retry-after-10", "Retry-After: 10\r\n", vec![10, 10]),
    ]
    .map(|(scenario, headers, expected)| {
        thread::spawn(move || {
            let (origin, _) =
                fails_for_good(refusal(503, headers), "HTTP status 503", expected.len() + 1);
            let waits = origin.waits();
            for (wait, at_least) in waits.iter().zip(&expected) {
                assert!(
                    *wait >= Duration::from_secs(*at_least),
                    "{scenario}: waited {waits:?}, not {expected:?}"
                );
            }
            let seconds: Vec<f64> = waits.iter().map(Duration::as_secs_f64).collect();
            json!({ "scenario": scenario, "waitSeconds": seconds })
        })
    })
    .map(|run| run.join().unwrap());

    fs::create_dir_all(telemetry.parent().unwrap()).unwrap();
    let recorded = json!({ "schemaVersion": 1, "runs": runs });
    fs::write(&telemetry, format!("{recorded:#}\n")).unwrap();
}

#[test]
fn a_host_asking_for_more_than_the_waiting_limit_is_not_waited_for() {
    // The second is more seconds than the program can count.
    for wait in ["31", "99999999999999999999999"] {
        let reply = refusal(503, &format!("Retry-After: {wait}\r\n"));
        let (_, out) = fails_for_good(reply, "HTTP status 503", 1);
        assert!(
            stderr(&out).contains("would pass the 30s limit"),
            "stderr: {}",
            stderr(&out)
        );
    }
}

#[test]
fn a_missing_plugin_is_asked_for_once() {
    // The header means nothing on an answer that asking again would not change.
    fails_for_good(refusal(404, "Retry-After: 1\r\n"), "HTTP status 404", 1);
}

#[test]
fn a_document_that_is_no_plugin_is_asked_for_once() {
    let origin = Origin::start(vec![served("version: : :\n")], Afterwards::RepeatLastReply);
    let out = lint_with_cache(&project_using(&origin), "cache");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(origin.requests(), 1);
    assert_eq!(retry_lines(&out), Vec::<String>::new());
    assert!(
        stderr(&out).contains("reading plugin version"),
        "stderr: {}",
        stderr(&out)
    );
}

#[test]
fn a_stale_cached_copy_is_used_after_one_failed_request() {
    // Refused, then cut off.
    for failure in [refusal(503, "Retry-After: 1\r\n"), String::new()] {
        let origin = Origin::start(vec![document(), failure], Afterwards::RepeatLastReply);
        let p = project_using(&origin);
        let fetched = lint_with_cache(&p, "cache");
        assert_eq!(fetched.status.code(), Some(0), "{}", stderr(&fetched));
        assert_eq!(origin.requests(), 1);

        let reused = lint_with_cache(&p, "cache");
        assert_eq!(reused.status.code(), Some(0), "{}", stderr(&reused));
        assert_eq!(origin.requests(), 2, "a revalidation is one request");
        assert_eq!(retry_lines(&reused), Vec::<String>::new());
        assert_eq!(reused.stdout, fetched.stdout);
    }
}

#[test]
fn a_stale_cached_copy_is_used_when_its_host_cannot_be_reached() {
    let origin = Origin::start(vec![document()], Afterwards::StopListening);
    let p = project_using(&origin);
    let fetched = lint_with_cache(&p, "cache");
    assert_eq!(fetched.status.code(), Some(0), "{}", stderr(&fetched));
    origin.thread.join().unwrap();

    let offline = lint_with_cache(&p, "cache");
    assert_eq!(offline.status.code(), Some(0), "{}", stderr(&offline));
    assert_eq!(retry_lines(&offline), Vec::<String>::new());
    assert_eq!(offline.stdout, fetched.stdout);
}
