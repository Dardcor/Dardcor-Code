use dardcor_debug::{Breakpoints, Event, Session, State};
use serde_json::json;
use std::{
    fs, thread,
    time::{Duration, Instant},
};
#[test]
#[ignore = "requires debugpy configured via DARDCOR_DAP_DEBUGPY and DARDCOR_DAP_DEBUGPY_ARGS"]
fn real_breakpoint_step_and_continue() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("probe.py");
    fs::write(&file, "x = 41\nx += 1\nprint(x)\n").unwrap();
    let mut s=Session::start(json!({"type":"debugpy","request":"launch","name":"probe","program":file,"cwd":dir.path(),"console":"internalConsole","python":std::env::var("DARDCOR_DAP_DEBUGPY").unwrap()}),false).unwrap();
    let bp = Breakpoints::from([(file, vec![(2, None)])]);
    let mut lines = vec![];
    let mut values = vec![];
    let start = Instant::now();
    while s.state() != State::Ended {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timeout {:?}",
            s.state()
        );
        for e in s.poll(bp.clone(), vec!["x".into()]) {
            match e {
                Event::Stack(frames) => lines.push(frames[0]["line"].as_u64().unwrap()),
                Event::Watch(_, v) => {
                    values.push(v);
                    s.control(if values.len() == 1 {
                        "next"
                    } else {
                        "continue"
                    })
                    .unwrap();
                }
                Event::Error(e) => panic!("{e}"),
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(lines, [2, 3]);
    assert_eq!(values, ["41", "42"]);
}
