mod support;

use katana_core::patch::blk;
use katana_core::sysex;
use katana_core::Model;
use katana_midi::{Cmd, Event};
use std::time::{Duration, Instant};
use support::{spawn, start, test_patch, wait_for, FakeAmp};

const T: Duration = Duration::from_secs(5);

fn amp() -> FakeAmp {
    FakeAmp::mk2((0..9).map(test_patch).collect())
}

fn is_temp(e: &Event, n: u8) -> bool {
    matches!(e, Event::TempPatch(p) if p.same_sound(&test_patch(n)))
}

/// Relative address of preamp gain (block `Patch_0`, byte 18).
fn gain_rel() -> u32 {
    Model::Mk2.blocks()[blk::PATCH_0].addr + 18
}

#[test]
fn connect_reads_names_current_channel_and_edit_buffer() {
    let amp = amp();
    let (_dev, rx) = spawn(&amp);
    let mut events = vec![];
    loop {
        let e = wait_for(&rx, T, |_| true);
        let done = matches!(e, Event::TempPatch(_));
        events.push(e);
        if done {
            break;
        }
    }
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Connected {
            model: Model::Mk2,
            ..
        }
    )));
    let names = events
        .iter()
        .find_map(|e| match e {
            Event::SlotNames(n) => Some(n.clone()),
            _ => None,
        })
        .expect("SlotNames");
    let want: Vec<String> = (0..9).map(|n| format!("TEST {n}")).collect();
    assert_eq!(names, want);
    assert!(events.iter().any(|e| matches!(e, Event::CurrentSlot(1))));
    assert!(is_temp(events.last().unwrap(), 1));
}

#[test]
fn mk2_select_writes_the_current_patch_number() {
    let amp = amp();
    let (dev, rx) = start(&amp);
    dev.send(Cmd::SelectSlot(6));
    wait_for(&rx, T, |e| matches!(e, Event::CurrentSlot(6)));
    loop {
        let e = wait_for(&rx, T, |_| true);
        assert!(!matches!(e, Event::TempEdited { .. }), "unexpected {e:?}");
        if matches!(e, Event::TempPatch(_)) {
            assert!(is_temp(&e, 6));
            break;
        }
    }
    let m = Model::Mk2;
    let sent = amp.sent();
    assert!(sent.contains(&m.dt1(0x00, m.current_patch_number(), &[0, 6])));
    let select = sysex::PATCH_SELECT;
    assert!(
        !sent
            .iter()
            .any(|s| m.parse_dt1(s).is_some_and(|d| d.addr == select)),
        "PATCH_SELECT was sent"
    );
}

#[test]
fn second_select_also_switches() {
    let amp = amp();
    let (dev, rx) = start(&amp);
    dev.send(Cmd::SelectSlot(6));
    wait_for(&rx, T, |e| is_temp(e, 6));
    dev.send(Cmd::SelectSlot(2));
    wait_for(&rx, T, |e| matches!(e, Event::CurrentSlot(2)));
    wait_for(&rx, T, |e| is_temp(e, 2));
}

#[test]
fn rapid_selects_end_on_the_last_channel() {
    let amp = amp();
    let (dev, rx) = start(&amp);
    for s in [3, 4, 5] {
        dev.send(Cmd::SelectSlot(s));
    }
    let (mut last_slot, mut last_temp) = (None, None);
    let end = Instant::now() + Duration::from_secs(3);
    while let Ok(e) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        match e {
            Event::CurrentSlot(s) => last_slot = Some(s),
            Event::TempPatch(p) => last_temp = Some(p),
            _ => {}
        }
    }
    assert_eq!(last_slot, Some(5));
    assert!(last_temp.expect("a TempPatch").same_sound(&test_patch(5)));
}

#[test]
fn knob_reports_are_ignored_while_the_channel_loads() {
    let amp = amp();
    let (dev, rx) = start(&amp);
    dev.send(Cmd::SelectSlot(6));
    // the amp only reports a knob after it has received the select (and echoed it)
    let m = Model::Mk2;
    let select = m.dt1(0x00, m.current_patch_number(), &[0, 6]);
    let deadline = Instant::now() + T;
    while !amp.sent().contains(&select) {
        assert!(Instant::now() < deadline, "select never reached the amp");
        std::thread::sleep(Duration::from_millis(1));
    }
    amp.turn_knob(gain_rel(), &[42]);
    // watch the whole load window: no event may be a knob report
    let mut seen: Vec<Event> = vec![];
    let end = Instant::now() + Duration::from_millis(300);
    while let Ok(e) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        seen.push(e);
    }
    assert!(
        !seen.iter().any(|e| matches!(e, Event::TempEdited { .. })),
        "{seen:?}"
    );
    std::thread::sleep(Duration::from_millis(700));
    amp.turn_knob(gain_rel(), &[42]);
    let rel = gain_rel();
    wait_for(
        &rx,
        T,
        |e| matches!(e, Event::TempEdited { rel: r, data } if *r == rel && data == &[42]),
    );
}

#[test]
fn unplug_during_select_reports_disconnect() {
    let amp = amp();
    let (dev, rx) = start(&amp);
    amp.set_unplugged(true);
    dev.send(Cmd::SelectSlot(4));
    wait_for(&rx, T, |e| matches!(e, Event::Disconnected(_)));
    wait_for(
        &rx,
        T,
        |e| matches!(e, Event::Error(m) if m.starts_with("Connection lost")),
    );
}

#[test]
fn silent_amp_times_out_with_an_error() {
    let amp = amp();
    let (dev, rx) = start(&amp);
    amp.set_silent_rq1(true);
    dev.send(Cmd::ReadTemp);
    wait_for(
        &rx,
        Duration::from_secs(2),
        |e| matches!(e, Event::Error(m) if m.starts_with("No reply from the amp")),
    );
}
