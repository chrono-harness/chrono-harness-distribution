//! Boundaries for manifest member and digest admission, shared by native tests and Verus.
#![allow(unexpected_cfgs)]

#[cfg(verus_keep_ghost)]
#[path = "../../distribution/src/asset_identity.rs"]
mod policy;
#[path = "../examples/release_observation.rs"]
mod release_observation;
#[cfg(not(verus_keep_ghost))]
use chrono_distribution::asset_identity as policy;
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::vpanic as panic;
#[cfg(verus_keep_ghost)]
use vstd::{prelude::*, string::StringSliceAdditionalSpecFns};

#[cfg(verus_keep_ghost)]
#[path = "support/git.rs"]
mod git;
#[cfg(verus_keep_ghost)]
#[path = "installation.rs"]
mod installation;
#[cfg(verus_keep_ghost)]
#[path = "support/transport.rs"]
mod transport;

#[cfg(verus_keep_ghost)]
use policy::cli;
#[cfg(not(verus_keep_ghost))]
#[allow(dead_code)]
#[path = "../../distribution/src/main.rs"]
mod cli;

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn download_stops_on_success_or_terminal_error() {
    struct Responses(Vec<(u8, bool)>, u8);
    impl policy::Transport<u8> for Responses {
        fn request(&mut self, attempt: u8, refresh: bool) -> Result<(), (u8, i32, String)> {
            self.0.push((attempt, refresh));
            if attempt == self.1 {
                return Ok(());
            }
            Err((attempt, 22, if self.1 == 0 { "403" } else { "618" }.into()))
        }
    }
    for (succeed, expected, attempts) in [
        (0, Err(1), 1),
        (1, Ok(()), 1),
        (2, Ok(()), 2),
        (3, Ok(()), 3),
        (4, Err(3), 3),
    ] {
        let mut http = Responses(Vec::new(), succeed);
        assert_eq!(policy::download_attempts(&mut http), expected);
        assert_eq!(http.0, &[(1, false), (2, true), (3, true)][..attempts]);
    }
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn fixed_components_stop_at_first_failure_and_attempt_one_complete_append() {
    use chrono_distribution::mise_install::{install_fixed_plan, match_environment};
    let plan = [2, 1, 3];
    for (stop, code, count) in [(2, 37, 1), (1, 37, 2), (3, 37, 3), (0, 23, 3)] {
        let mut probe = Components {
            stop,
            calls: vec![],
            output: vec![],
        };
        assert_eq!(install_fixed_plan(&mut probe, &plan), Err(code));
        assert_eq!(
            probe.calls.iter().map(|v| v.0).collect::<Vec<_>>(),
            plan[..count]
        );
        if stop == 0 {
            assert_eq!(probe.output, [("B=b\nA=a\nC=c\n".to_string(), Err(23))]);
        } else {
            assert!(probe.output.is_empty());
        }
    }
    let a = "A".to_string();
    let b = "B".to_string();
    assert!(!match_environment(&[a.clone(), a.clone()], &["A", "B"]));
    assert!(match_environment(&[b, a], &["A", "B"]));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn failed_signal_setup_stops_install_and_removes_only_the_work_directory() {
    use chrono_distribution::mise_install::{
        Scratch, diagnostic, finish_install, guarded_install, install_traps,
    };
    let mut probe = SignalProbe {
        log: vec![],
        fail_read: 0,
        fail_set: 2,
        ignore: 0,
    };
    let (guard, result) = guarded_install(
        true,
        || install_traps(&mut probe, [1, 2, 15], 1).map_err(|e| diagnostic(format!("failed {e}"))),
        || panic!("must not install after signal failure"),
    );
    assert!(guard.is_none());
    assert_eq!(probe.log.last(), Some(&TrapEvent::Restore(1, !1)));
    let trace = std::cell::RefCell::new(Vec::new());
    let error = finish_install(
        true,
        result,
        |message| trace.borrow_mut().push(message),
        "work",
        None,
        |kind, path| {
            assert_eq!(kind, Scratch::Work);
            trace.borrow_mut().push(path.to_owned());
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(error.status, 1);
    assert!(error.message.is_none());
    assert_eq!(trace.into_inner(), ["failed 9", "work"]);
    let direct = finish_install(
        false,
        Err(diagnostic("native".into())),
        |_| panic!(),
        "temp",
        Some("downloads"),
        |_, _| panic!(),
    )
    .unwrap_err();
    assert_eq!(direct.message.as_deref(), Some("native"));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn signal_installation_restores_only_the_successful_prefix() {
    use TrapEvent::{Read, Restore, Set};
    use chrono_distribution::mise_install::install_traps;

    let signals = [1, 2, 15];
    let hup = [Read(1, Ok((!1, 0))), Set(1, Ok(()))];
    let int = [Read(2, Ok((!2, 0))), Set(2, Ok(()))];
    for ignore in [0, 2] {
        let mut prefix = hup.to_vec();
        let mut reverse = vec![Restore(1, !1)];
        if ignore == 2 {
            prefix.push(Read(2, Ok((!2, 1))));
        } else {
            prefix.extend(int);
            reverse.insert(0, Restore(2, !2));
        }
        for (fail_read, fail_set, expected) in [(15, 0, Err(7)), (0, 15, Err(9)), (0, 0, Ok(()))] {
            let mut io = SignalProbe {
                log: vec![],
                fail_read,
                fail_set,
                ignore,
            };
            let mut trace = prefix.clone();
            let mut rollback = reverse.clone();
            if fail_read == 15 {
                trace.push(Read(15, Err(7)));
            } else {
                trace.push(Read(15, Ok((!15, 0))));
                trace.push(Set(15, expected));
            }
            let result = install_traps(&mut io, signals, 1);
            assert_eq!(result.as_ref().map(|_| ()).map_err(|e| *e), expected);
            if let Ok(mut saved) = result {
                assert_eq!(io.log, trace);
                rollback.insert(0, Restore(15, !15));
                restore_traps(&mut io, &mut saved);
                assert!(saved.is_empty());
            }
            trace.extend(rollback);
            assert_eq!(io.log, trace);
        }
    }
    let mut io = SignalProbe {
        log: vec![],
        fail_read: 2,
        fail_set: 15,
        ignore: 1,
    };
    assert_eq!(install_traps(&mut io, signals, 1), Err(7));
    assert_eq!(io.log, [Read(1, Ok((!1, 1))), Read(2, Err(7))]);
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn dynamic_install_aborts_before_using_partial_data() {
    use chrono_distribution::mise_install::{
        page_directory, page_inputs, prepare_seed, write_recipe,
    };
    for (owner, repo) in [
        ("a@b", "c"),
        ("a", "b@c"),
        ("", "r"),
        ("..", "r"),
        ("a", "a/b"),
    ] {
        assert!(page_directory(owner, repo).is_none());
    }
    assert_ne!(page_directory("x", "y-z"), page_directory("x-y", "z"));
    assert_ne!(page_directory("x", "z"), page_directory("y", "z"));
    let log = std::cell::RefCell::new(Vec::new());
    for stop in 1..=5 {
        log.borrow_mut().clear();
        let step = |n: u8| {
            log.borrow_mut().push(n);
            if stop == n { Err(n) } else { Ok(()) }
        };
        let result = prepare_seed(|| step(1), || step(2), || step(3).map(|_| 42), || step(4));
        assert_eq!(result, if stop < 5 { Err(stop) } else { Ok(42) });
        assert_eq!(*log.borrow(), (1..=stop.min(4)).collect::<Vec<_>>());
    }
    for observed in [true, false] {
        let result = page_inputs(
            false,
            observed,
            || Err(23),
            || Err(22),
            || -> Result<(), i32> { panic!() },
        );
        assert_eq!(result, Err(if observed { 23 } else { 22 }));
        let read = page_inputs(
            true,
            observed,
            || panic!(),
            || panic!(),
            || Ok::<_, i32>(17),
        );
        assert_eq!(read, Ok(17));
        let failed = write_recipe(
            observed,
            "request",
            |_| Err::<u8, _>(7),
            |_| panic!(),
            |_| Err::<u8, _>(9),
            |_| panic!(),
        );
        assert_eq!(failed, Err(if observed { 7 } else { 9 }));
    }
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn release_pages_use_returned_headers_and_stop_at_the_first_error() {
    use chrono_distribution::mise_install::{PageError, ReleasePages, read_pages};
    struct Source {
        requests: Vec<u64>,
        reads: Vec<u64>,
        fail_fetch: bool,
    }
    impl ReleasePages<u64, u8> for Source {
        fn fetch(&mut self, page: u64) -> Result<u64, u8> {
            assert!(page <= 3);
            self.requests.push(page);
            if page == 3 && self.fail_fetch {
                return Err(9);
            }
            Ok(page + 20)
        }
        fn resolve(&mut self, header: u64) -> Result<String, u8> {
            self.reads.push(header);
            match header {
                21 | 22 => Ok("next".into()),
                23 => Err(11),
                _ => panic!("not a fetched header"),
            }
        }
    }
    for (fail_fetch, error, read) in [(true, 9, 2), (false, 11, 3)] {
        let mut source = Source {
            requests: vec![],
            reads: vec![],
            fail_fetch,
        };
        assert_eq!(read_pages(&mut source), Err(PageError::Command(error)));
        assert_eq!(source.requests, [1, 2, 3]);
        assert_eq!(source.reads, &[21, 22, 23][..read]);
    }
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn installation_decisions_stop_at_the_first_failure() {
    use chrono_distribution::mise_install::*;
    let seen = std::cell::RefCell::new(Vec::new());
    let outputs = checked_map(&[1, 2, 3], |i| {
        seen.borrow_mut().push(*i);
        if *i == 2 { Err(7) } else { Ok(*i) }
    });
    assert_eq!(outputs, Err(7));
    assert_eq!(seen.into_inner(), vec![1, 2]);
    assert_eq!(
        install_commands(2, || Err(9), || panic!("continued")),
        Err(9)
    );
    assert_eq!(
        install_commands(0, || panic!("ran empty install"), || Err(3)),
        Err(3)
    );
    assert!(matches!(
        binding(true, "mise", true, false, Some(&9)),
        Binding::Recorded
    ));
    assert!(matches!(
        binding(false, "mise", true, false, Some(&9)),
        Binding::Search
    ));
    assert!(matches!(
        binding(false, "mise", true, true, Some(&9)),
        Binding::Verified(9)
    ));
    assert!(matches!(
        binding(false, "tool", true, false, None::<&u8>),
        Binding::Which
    ));
    for invalid in ["", ".", "..", "x/y", "/x"] {
        assert!(!executable_name(invalid.as_bytes()));
    }
    assert!(executable_name(b".tool"));
    assert!(!permitted_text(TextKind::Credential, b""));
    assert!(!permitted_text(TextKind::Credential, b"abc def"));
    assert!(!permitted_text(TextKind::Selector, b""));
    assert!(permitted_text(TextKind::Selector, b"a b"));
    assert!(!permitted_text(TextKind::Output, b"ok\nBAD=1"));
    assert!(matches!(
        advance_page(u64::MAX, "next"),
        PageResult::Overflow
    ));
    assert!(matches!(
        advance_page(u64::MAX, "done"),
        PageResult::Complete
    ));
    assert!(matches!(advance_page(1, "next"), PageResult::Continue(2)));
    assert!(matches!(advance_page(1, "other"), PageResult::Invalid));
    assert!(matches!(
        publication(Some(0), false),
        Publish::RemoveOverlay
    ));
    assert!(matches!(publication(Some(1), true), Publish::WriteOverlay));
    assert!(matches!(publication(None, true), Publish::RemoveReceipt));
    assert!(matches!(publication(None, false), Publish::WriteReceipt));
    assert!(published_environment(2, 2, 0));
    assert!(!published_environment(2, 2, 1));
    assert!(!published_environment(3, 2, 0));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn release_download_obeys_retry_and_identity_limits() {
    use policy::{Download, Expected, download_result, expectation, published_tag, unique_upload};
    assert!(matches!(
        download_result(false, 22, "618", 2),
        Download::Retry
    ));
    assert!(matches!(
        download_result(false, 22, "618", 3),
        Download::Fail
    ));
    assert!(matches!(
        download_result(false, 22, "403", 1),
        Download::Fail
    ));
    assert!(matches!(download_result(true, 0, "200", 1), Download::Done));
    let hash = "a".repeat(64);
    assert!(matches!(expectation(Some(&hash), None), Some(Expected::Hash(h)) if h == hash));
    assert!(matches!(
        expectation(None, Some("doc")),
        Some(Expected::Document("doc"))
    ));
    assert!(expectation(Some(&hash), Some("doc")).is_none());
    assert!(expectation(Some("bad"), None).is_none());
    assert!(expectation(None, None).is_none());
    assert!(!published_tag(true, "v1", "v1"));
    assert!(!published_tag(false, "v2", "v1"));
    assert!(published_tag(false, "v1", "v1"));
    assert!(!unique_upload(true, "uploaded"));
    assert!(!unique_upload(false, "open"));
    assert!(unique_upload(false, "uploaded"));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn process_exits_and_registry_failures_keep_their_origin() {
    use chrono_distribution::mise_install::{process_code, require_registered, result_status};
    assert_eq!(process_code(Some(17), Some(9)), 17);
    assert_eq!(process_code(None, Some(9)), 137);
    assert_eq!(process_code(None, None), 129);
    assert_eq!(process_code(Some(256), None), 1);
    assert_eq!(process_code(None, Some(i32::MAX)), 1);
    assert!(result_status(false, 0).is_ok());
    assert_eq!(result_status(true, 0).unwrap_err().status, 1);
    assert_eq!(result_status(false, 9).unwrap_err().status, 9);
    let empty = require_registered(vec![]).unwrap_err();
    assert_eq!(empty.status, 4);
    assert!(empty.message.is_none());
    assert_eq!(
        require_registered(vec!["a".into(), "b".into()]).unwrap(),
        ["a", "b"]
    );
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn fixed_component_lock_requires_unique_origin_and_revision() {
    use chrono_distribution::mise_install::{
        component_pin, composite_layout, registration_bytes, selected_component,
    };
    let ids = (Some(4), Some(9));
    assert!(component_pin(1, ids, ids, true, Some("oid"), "oid"));
    assert!(!component_pin(2, ids, ids, true, Some("oid"), "oid"));
    assert!(!component_pin(
        1,
        ids,
        (Some(4), Some(8)),
        true,
        Some("oid"),
        "oid"
    ));
    assert!(!component_pin(
        1,
        (None, None),
        (None, None),
        true,
        Some("oid"),
        "oid"
    ));
    assert!(!component_pin(1, ids, ids, false, Some("oid"), "oid"));
    assert!(!component_pin(1, ids, ids, true, Some("changed"), "oid"));
    assert!(composite_layout("composite", "bash", 1, 1));
    assert!(!composite_layout("composite", "bash", 1, 2));
    assert!(!composite_layout("composite", "bash", 0, 0));
    assert!(registration_bytes(
        b"repo",
        b"tool",
        b"CHRONO_CI_A_EXECUTABLE",
        true,
        true,
        true
    ));
    assert!(!registration_bytes(
        b"repo",
        b"tool",
        b"CHRONO_CI_A_EXECUTABLE",
        true,
        true,
        false
    ));
    assert!(selected_component(b"id", &[b'a'; 40], true, true));
    assert!(!selected_component(b"id", &[b'a'; 40], false, true));
    assert!(!selected_component(b"id", &[b'a'; 40], true, false));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn named_channel_precedes_command_lookup_and_malformed_bytes_never_launch() {
    use chrono_distribution::mise_install::{
        Channel, channel, command_path, digest_matches, scratch_owned,
    };
    assert!(matches!(channel("stable", true), Channel::Named));
    assert!(matches!(channel("preview", false), Channel::Named));
    assert!(matches!(channel("v1.2.3", true), Channel::Grep));
    assert!(matches!(channel("v1.2.3", false), Channel::Exact(true)));
    assert!(matches!(channel("v1.2", false), Channel::Exact(false)));
    for input in ["", "v1.2.3\n", "_", "stable/", "é"] {
        assert!(matches!(channel(input, true), Channel::Invalid));
    }
    assert_eq!(
        command_path(true, 7, Err, |_| panic!("unexpected direct run")),
        Err::<(), _>(7)
    );
    assert_eq!(
        command_path(false, 9, |_| panic!("unexpected host run"), Ok),
        Ok::<_, ()>(9)
    );
    assert!(digest_matches("a", "a"));
    assert!(!digest_matches("a", "A"));
    assert!(scratch_owned(true, true, true));
    assert!(!scratch_owned(false, true, true));
    assert!(!scratch_owned(true, false, true));
    assert!(!scratch_owned(true, true, false));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn exact_channel_tags_require_complete_version_and_suffix_parts() {
    use chrono_distribution::mise_install::exact_tag;
    for tag in ["v0.0.0", "v01.2.3", "v1.23.405-rc-1.2", "v1.2.3--"] {
        assert!(exact_tag(tag.as_bytes()), "{tag}");
    }
    for tag in [
        "",
        "v",
        "1.2.3",
        "V1.2.3",
        "v.2.3",
        "v1..3",
        "v1.2.",
        "v1.2",
        "v1.2.3.4",
        "v1.2.3-",
        "v1.2.3-a.",
        "v1.2.3-a..b",
        "v1.2.3-.rc",
        "v1.2.3+build",
        "v1.2.3-a_b",
    ] {
        assert!(!exact_tag(tag.as_bytes()), "{tag}");
    }
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn manifest_checks_reject_the_first_invalid_field() {
    use policy::{AssetFault, admit_asset, check_members};
    assert!(matches!(admit_asset(b"..", b"", 0), Err(AssetFault::Name)));
    assert!(matches!(
        admit_asset(b"tool", b"", 1),
        Err(AssetFault::Identity)
    ));
    assert!(admit_asset(b"tool", &[b'a'; 64], 1).is_ok());
    let a = "a".to_string();
    let b = "b".to_string();
    let prior = check_members(false, None, vec![&a]).unwrap();
    assert_eq!(
        check_members(true, Some(prior.clone()), vec![&b]),
        Err("release has no installer")
    );
    assert_eq!(
        check_members(false, Some(prior.clone()), vec![&b]),
        Err("platform release members differ")
    );
    assert_eq!(check_members(false, Some(prior), vec![&a]), Ok(vec![&a]));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn cleanup_probes_only_nonmarkers_and_stops_at_the_first_failed_removal() {
    let marker = policy::entry_regular(true, || -> Result<bool, u8> { panic!("probed marker") });
    assert_eq!(marker, Ok(false));
    assert_eq!(policy::entry_regular(false, || Err(8)), Err(8));
    assert_eq!(policy::entry_regular(false, || Ok::<_, u8>(true)), Ok(true));

    let removed = std::cell::RefCell::new(Vec::new());
    let result = policy::remove_files(&[5, 3, 1], |file| {
        removed.borrow_mut().push(*file);
        if *file == 3 { Err(11) } else { Ok(()) }
    });
    assert_eq!(result, Err(11));
    assert_eq!(removed.into_inner(), [5, 3]);
    let empty = policy::remove_files(&[], |_: &u8| -> Result<(), u8> { panic!("empty") });
    assert_eq!(empty, Ok(true));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn maintenance_respects_the_gate_and_only_counts_removals() {
    use policy::{CleanupEntry, count_stage, maintain_gate, record_entry, unlink_if};
    assert_eq!(
        unlink_if(Ok(false), || -> Result<(), u8> { panic!("foreign owner") }),
        Ok(())
    );
    assert_eq!(unlink_if(Err(6), || panic!("unknown owner")), Err(6));
    assert_eq!(unlink_if(Ok(true), || Err(7)), Err(7));
    let mut removals = 0;
    let result = unlink_if(Ok(true), || {
        removals += 1;
        Ok::<(), u8>(())
    });
    assert_eq!((result, removals), (Ok(()), 1));
    let mut inventory = Vec::new();
    assert!(record_entry(&mut inventory, 1, CleanupEntry::Marker));
    assert!(record_entry(&mut inventory, 2, CleanupEntry::Remove));
    assert!(!record_entry(&mut inventory, 3, CleanupEntry::Preserve));
    assert_eq!(inventory, [2]);
    let skip = |_: u8| -> Result<usize, u8> { panic!("no acquired gate") };
    assert_eq!(
        maintain_gate(0, 2, || panic!("invalid retention"), skip),
        Err(2)
    );
    assert_eq!(maintain_gate(1, 2, || Ok(None), skip), Ok(0));
    assert_eq!(maintain_gate(1, 2, || Err(4), skip), Err(4));
    assert_eq!(maintain_gate(1, 2, || Ok(Some(7)), Err), Err(7));
    let name = b"stage-0123456789abcdef";
    assert_eq!(
        count_stage(5, b"other", || 8, || panic!("not a stage")),
        Ok(5)
    );
    assert_eq!(count_stage(5, name, || 8, || Ok(false)), Ok(5));
    assert_eq!(count_stage(5, name, || 8, || Ok(true)), Ok(6));
    assert_eq!(count_stage(5, name, || 8, || Err(7)), Err(7));
    assert_eq!(count_stage(usize::MAX, name, || 8, || Ok(true)), Err(8));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn publication_skips_inapplicable_filesystem_operations() {
    use policy::prepare_destination;
    let absent = || -> bool { panic!("probed an absent destination") };
    let unexpected = || -> u8 { panic!("rejected an eligible destination") };
    assert_eq!(
        prepare_destination(false, absent, unexpected, || Ok(false)),
        Ok(false)
    );
    assert_eq!(
        prepare_destination(true, || false, || 17u8, || panic!("created a parent")),
        Err(17)
    );
    assert_eq!(
        prepare_destination(true, || true, unexpected, || Err(23)),
        Err(23)
    );
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn writer_lock_and_existing_marker_preserve_the_first_error() {
    use policy::{StageLock, claim_marker, maintenance_writer};
    let no_check = || -> Result<bool, u8> { panic!("no existing marker") };
    let no_error = || -> u8 { panic!("unexpected ownership error") };
    assert_eq!(claim_marker(Ok(()), no_check, no_error), Ok(()));
    assert_eq!(claim_marker(Err((false, 8)), no_check, no_error), Err(8));
    let exists = Err((true, 17));
    assert_eq!(claim_marker(exists, || Err(19), no_error), Err(19));
    assert_eq!(claim_marker(exists, || Ok(true), no_error), Ok(()));
    assert_eq!(claim_marker(exists, || Ok(false), || 21), Err(21));

    let missing = |e: &u8| *e == 2;
    let no_file = |_: u8| -> StageLock<u8, u8> { panic!("no open gate") };
    assert_eq!(maintenance_writer(Err(2), missing, no_file), Ok(None));
    assert_eq!(maintenance_writer(Err(13), missing, no_file), Err(13));
    let open = Ok(42);
    assert_eq!(
        maintenance_writer(open, missing, |_| StageLock::Busy),
        Ok(None)
    );
    assert_eq!(
        maintenance_writer(open, missing, |_| StageLock::Failed(9)),
        Err(9)
    );
    assert_eq!(
        maintenance_writer(open, missing, StageLock::Acquired),
        Ok(Some(42))
    );
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn stage_observations_preserve_the_first_error_and_skip_irrelevant_reads() {
    use policy::{stage_directory, stage_owner};
    assert_eq!(
        stage_directory::<u8, _>(false, 3, || panic!("not a directory")),
        Ok(false)
    );
    assert_eq!(stage_directory(true, 3, || Err(7)), Err(7));
    for (age, eligible) in [(None, false), (Some(2), false), (Some(3), true)] {
        assert_eq!(stage_directory::<u8, _>(true, 3, || Ok(age)), Ok(eligible));
    }
    let missing = |code: &u8| *code == 2;
    let skip = |_: u8| -> Result<bool, u8> { panic!("no marker to compare") };
    assert_eq!(stage_owner(Err(2), missing, skip), Ok(false));
    assert_eq!(stage_owner(Err(13), missing, skip), Err(13));
    assert_eq!(stage_owner(Ok(5), missing, |id| Ok(id == 5)), Ok(true));
    assert_eq!(stage_owner(Ok(6), missing, |id| Ok(id == 5)), Ok(false));
    assert_eq!(stage_owner(Ok(5), missing, |_| Err(9)), Err(9));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn maintenance_uses_the_entire_raw_name() {
    use policy::{CleanupEntry, cleanup_entry, stage_name};
    for name in ["payload-0", "backup-19", "lock", "launcher", "release.json"] {
        assert!(matches!(
            cleanup_entry(false, true, name.as_bytes()),
            CleanupEntry::Remove
        ));
        assert!(matches!(
            cleanup_entry(false, false, name.as_bytes()),
            CleanupEntry::Preserve
        ));
    }
    for name in ["backup-", "payload-0x", "payload", "unknown", "lock.bak"] {
        assert!(matches!(
            cleanup_entry(false, true, name.as_bytes()),
            CleanupEntry::Preserve
        ));
    }
    assert!(matches!(
        cleanup_entry(false, true, b"backup-\xff"),
        CleanupEntry::Preserve
    ));
    assert!(stage_name(b"stage-0123456789abcdef"));
    assert!(!stage_name(b"stage-0123456789abcdefx"));
    assert!(!stage_name(b"Stage-0123456789abcdef"));
}

#[cfg(all(test, not(verus_keep_ghost)))]
#[test]
fn dispatch_preserves_the_handler_and_exact_arguments() {
    let call = |words: &[String]| {
        cli::dispatch(
            words,
            |tail| (0, tail.to_vec()),
            |tail| (1, tail.to_vec()),
            |tail| (2, tail.to_vec()),
            |tail| (3, tail.to_vec()),
            |all| (4, all.to_vec()),
        )
    };
    assert_eq!(call(&[]), (4, Vec::new()));
    for (name, handler) in [
        ("install-fixed-components", 0),
        ("install-component-action", 1),
        ("launch-release-v1", 2),
        ("install-mise", 3),
    ] {
        let args = [name.to_string(), "--".to_string(), "a b".to_string()];
        assert_eq!(call(&args), (handler, args[1..].to_vec()));
        let similar = [format!("{name}x")];
        assert_eq!(call(&similar), (4, similar.to_vec()));
    }
}

verus! {
fn deployed_release() -> &'static str {
    include_str!("../../../.github/workflows/release.yml")
}

fn exercise_before_upload(build: usize, exercise: usize, step: usize, upload: usize) -> (ok: bool)
    ensures ok == (build < exercise && step < upload),
{ build < exercise && step < upload }
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn release_exercises_the_locked_binary_before_upload() {
    let checks = |source: &str| {
        let workflow: serde_yaml_ng::Value = serde_yaml_ng::from_str(source).unwrap();
        let steps = workflow["jobs"]["build"]["steps"].as_sequence().unwrap();
        let Some(upload) = steps.iter().position(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|s| s.starts_with("actions/upload-artifact@"))
        }) else {
            return false;
        };
        steps.iter().enumerate().any(|(index, step)| {
            let Some(run) = step["run"].as_str() else { return false };
            let commands: Vec<_> = run.lines().map(str::trim).collect();
            let build = commands.iter().position(|line| *line ==
                "cargo build --release --locked --manifest-path crates/distribution/Cargo.toml");
            let exercise = commands.iter().position(|line| *line ==
                "cargo run --quiet --release --locked --manifest-path crates/distribution-tests/Cargo.toml --example release_observation -- --build");
            step.get("if").is_none()
                && step.get("continue-on-error").is_none()
                && step["env"]["PLATFORM"] == "${{ matrix.platform }}"
                && matches!((build, exercise), (Some(b), Some(e)) if exercise_before_upload(b, e, index, upload))
        })
    };
    let source = deployed_release();
    assert!(checks(source));
    assert!(!checks(&source.replace("-- --build", "-- --skip")));
    let without_observer = source
        .lines()
        .filter(|line| !line.contains("--example release_observation"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!checks(&without_observer));
    assert!(!checks(
        &source.replace("actions/upload-artifact@", "actions/other@")
    ));
}

verus! {
fn deployed_native_check() -> (&'static str, &'static str) {
    (include_str!("../../../check.sh"),
     include_str!("../../../.chrono-harness/ci/native-check.json"))
}

fn deployed_ci_installer() -> (&'static str, &'static str) {
    (include_str!("../../../.chrono-harness/ci/install.sh"),
     include_str!("../../../.chrono-harness/ci/component.json"))
}

fn deployed_host_inputs() -> (&'static str, &'static str, &'static str, &'static str) {
    (include_str!("../../../.github/roadmap.cjs"),
     include_str!("../../../.github/workflows/issue-roadmap.yml"),
     concat!(include_str!("../../../.chrono-harness/install-tools.sh"), "\0",
             include_str!("../../../.chrono-harness/installer/request.json")),
     include_str!("../../../.chrono-harness/setup-maintenance.sh"))
}

fn matches_host_template(
    roadmap: &String, workflow: &String, installer: &String, maintenance: &String,
) -> (matched: bool)
    ensures matched == (
        roadmap@ == "42758eb3b762093ec764d7c1b83e5c3d67122eee1379e4d9838839557ac6345b"@
        && workflow@ == "677d93bce41c2935728e0fd932a9e1e0c1780904cd06ce3daa56301443a44a0a"@
        && installer@ == "e5a469d1a5ae42488b26de34e1a5870ce13a10ad457ebcbd024bec2519d6707d"@
        && maintenance@ == "9f9266980667e120b253d2a2c1328ea5d6344d5c654d3d071902adb49255141d"@
    ),
{
    roadmap.eq(&"42758eb3b762093ec764d7c1b83e5c3d67122eee1379e4d9838839557ac6345b".to_string())
        && workflow.eq(&"677d93bce41c2935728e0fd932a9e1e0c1780904cd06ce3daa56301443a44a0a".to_string())
        && installer.eq(&"e5a469d1a5ae42488b26de34e1a5870ce13a10ad457ebcbd024bec2519d6707d".to_string())
        && maintenance.eq(&"9f9266980667e120b253d2a2c1328ea5d6344d5c654d3d071902adb49255141d".to_string())
}

fn expect(ok: bool)
    requires ok,
{
    if !ok { panic!(); }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn action_install_selects_only_the_three_published_runner_platforms() {
    #[cfg(verus_keep_ghost)] use policy::mise_install::{ActionPlatform,action_platform,action_output};
    #[cfg(not(verus_keep_ghost))] use chrono_distribution::mise_install::{ActionPlatform,action_platform,action_output};
    proof {reveal_strlit("Linux");reveal_strlit("X64");reveal_strlit("ARM64");reveal_strlit("macOS");reveal_strlit("Windows");
        assert("Linux"@[0] != "macOS"@[0]);
        assert("X64"@[0] != "ARM64"@[0]);
        assert("Windows"@[0] != "Linux"@[0]);
        assert("Windows"@[0] != "macOS"@[0]);
    }
    expect(action_platform("Linux","X64") matches ActionPlatform::LinuxX64);
    expect(action_platform("Linux","ARM64") matches ActionPlatform::LinuxArm64);
    expect(action_platform("macOS","ARM64") matches ActionPlatform::MacArm64);
    expect(action_platform("macOS","X64") matches ActionPlatform::Unsupported);
    expect(action_platform("Windows","X64") matches ActionPlatform::Unsupported);
    let missing = action_output(false,true);
    expect(!missing.0 && !missing.1);
    let outputs = action_output(true,false);
    expect(!outputs.0 && outputs.1);
    let both = action_output(true,true);
    expect(both.0 && both.1);
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn hosted_ci_consumes_action_outputs_and_keeps_pinned_mise_fallbacks() {
    let (launcher, declaration) = deployed_ci_installer();
    assert!(launcher.contains(r#"ci-install-component-v1 "$directory/component.json""#));
    let request: serde_json::Value = serde_json::from_str(declaration).unwrap();
    assert_eq!(request["recipe"], ".config/mise/conf.d/chrono-harness.toml");
    assert_eq!(request["stage_prefix"], "distribution-mise.");
    let declared: Vec<&str> = request["tools"].as_array().unwrap().iter()
        .map(|value| value.as_str().unwrap()).collect();
    assert!(declared.contains(&"chrono-ci"));
    assert!(declared.contains(&"chrono-judge-ci=CHRONO_CI_JUDGE_CI_EXECUTABLE"));
    assert!(declared.contains(&"chrono-host-bootstrap=CHRONO_CI_HOST_BOOTSTRAP_EXECUTABLE"));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn package_and_install_inputs_stay_bound_until_publication() {
    proof {
        reveal_strlit(""); reveal_strlit("dirty"); reveal_strlit("other"); reveal_strlit("one");
        reveal_strlit("chrono-release-plan/v1"); reveal_strlit("chrono-install/v1");
        assert("chrono-release-plan/v1"@.len() != "other"@.len());
        assert("chrono-install/v1"@.len() != "other"@.len());
        assert("one"@.len() != "other"@.len());
    }
    expect(policy::pack_plan("chrono-release-plan/v1",1));
    expect(!policy::pack_plan("chrono-release-plan/v1",0));
    expect(!policy::pack_plan("other",1));
    expect(policy::install_declaration("chrono-install/v1",1,1));
    expect(!policy::install_declaration("chrono-install/v1",1,0));
    expect(!policy::install_declaration("chrono-install/v1",0,1));
    expect(!policy::install_declaration("other",1,1));
    expect(policy::clean_source(""));
    expect(!policy::clean_source("dirty"));
    expect(policy::absent_output(1,false));
    expect(!policy::absent_output(0,false));
    expect(!policy::absent_output(1,true));
    expect(policy::available_asset("one","one",true));
    expect(!policy::available_asset("one","one",false));
    expect(!policy::available_asset("one","other",true));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn explicit_source_modes_and_https_bytes() {
    use policy::SourceMode;
    proof { reveal_strlit("curl"); reveal_strlit(""); }
    expect(matches!(policy::source_mode(true,false,false),SourceMode::Directory));
    expect(matches!(policy::source_mode(true,false,true),SourceMode::Invalid));
    expect(matches!(policy::source_mode(false,true,false),SourceMode::Https));
    expect(matches!(policy::source_mode(true,true,true),SourceMode::Invalid));
    expect(matches!(policy::source_mode(false,false,true),SourceMode::Invalid));
    expect(policy::directory_source(true,true));
    expect(!policy::directory_source(false,true));
    expect(!policy::directory_source(true,false));
    expect(!policy::https_source(None,"curl"));
    expect(!policy::https_source(Some(&[]),"curl"));
    expect(!policy::https_source(Some(&[97u8]),""));
    expect(policy::https_source(Some(&[97u8,47,98]),"curl"));
    expect(!policy::https_source(Some(&[97u8,63]),"curl"));
    expect(!policy::https_source(Some(&[35u8]),"curl"));
    expect(!policy::https_source(Some(&[10u8]),"curl"));
    expect(!policy::https_source(Some(&[13u8]),"curl"));
    expect(!policy::https_source(Some(&[64u8]),"curl"));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn only_registered_options_repeat_for_each_product_command() {
    use policy::{ProductCommand::*, command_option};
    proof {
        reveal_strlit("--tool"); reveal_strlit("--input"); reveal_strlit("--replace"); reveal_strlit("--output");
        reveal_strlit("--root"); reveal_strlit("--asset-root"); reveal_strlit("--plan");
        reveal_strlit("--host-root"); reveal_strlit("--keep-seconds");
        assert("--root"@ != "--tool"@) by { assert("--root"@[2] != "--tool"@[2]); }
        assert("--root"@ != "--input"@) by { assert("--root"@.len() != "--input"@.len()); }
        assert("--tool"@ != "--asset-root"@) by { assert("--tool"@.len() != "--asset-root"@.len()); }
        assert("--tool"@ != "--output"@) by { assert("--tool"@.len() != "--output"@.len()); }
        assert("--tool"@ != "--plan"@) by { assert("--tool"@[2] != "--plan"@[2]); }
        assert("--tool"@ != "--host-root"@) by { assert("--tool"@.len() != "--host-root"@.len()); }
        assert("--replace"@ != "--input"@) by { assert("--replace"@.len() != "--input"@.len()); }
        assert("--replace"@ != "--tool"@) by { assert("--replace"@.len() != "--tool"@.len()); }
        assert("--output"@ != "--tool"@) by { assert("--output"@.len() != "--tool"@.len()); }
        assert("--output"@ != "--input"@) by { assert("--output"@.len() != "--input"@.len()); }
        assert("--keep-seconds"@ != "--input"@) by { assert("--keep-seconds"@.len() != "--input"@.len()); }
        assert("--keep-seconds"@ != "--tool"@) by { assert("--keep-seconds"@.len() != "--tool"@.len()); }
    }
    expect(!command_option(&Assemble, "--input", 0));
    expect(!command_option(&Adopt, "--tool", 0));
    expect(command_option(&Pack,"--root",1));
    expect(!command_option(&Pack,"--root",2));
    expect(!command_option(&Pack,"--tool",1));
    expect(command_option(&Assemble,"--input",2));
    expect(!command_option(&Assemble,"--output",2));
    expect(command_option(&Adopt,"--tool",2));
    expect(!command_option(&Adopt,"--replace",2));
    expect(command_option(&Install,"--host-root",1));
    expect(!command_option(&Install,"--tool",1));
    expect(command_option(&Maintain,"--keep-seconds",1));
    expect(!command_option(&Maintain,"--keep-seconds",2));
}

#[cfg(verus_keep_ghost)]
fn numbered_payload(name: &[u8])
    requires name@ == "payload-".spec_bytes() + seq![48u8],
{
    let ghost prefix = "payload-".spec_bytes();
    assert(name@.take(prefix.len() as int) =~= prefix);
    assert(name@.skip(prefix.len() as int) =~= seq![48u8]);
    expect(matches!(policy::cleanup_entry(false,true,name),policy::CleanupEntry::Remove));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn maintenance_preserves_unknown_entries_and_rejects_zero_retention() {
    use policy::CleanupEntry;
    expect(matches!(policy::cleanup_entry(true,false,".prepared".as_bytes()),CleanupEntry::Marker));
    expect(matches!(policy::cleanup_entry(false,true,"release.json".as_bytes()),CleanupEntry::Remove));
    expect(matches!(policy::cleanup_entry(false,false,"lock".as_bytes()),CleanupEntry::Preserve));
    expect(!policy::positive_retention(0));
    expect(policy::positive_retention(1));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn promotion_requires_both_versions_and_preserves_the_pair() {
    let before = "from".to_owned();
    let after = "to".to_owned();
    expect(matches!(policy::promotion(None,None), Ok(None)));
    expect(policy::promotion(Some(&before),None).is_err());
    expect(policy::promotion(None,Some(&after)).is_err());
    let (source, target) = policy::promotion(Some(&before),Some(&after)).unwrap().unwrap();
    expect(source.eq(&before) && target.eq(&after));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn generated_launcher_platforms_and_steps() {
    use policy::{launcher_platform, launcher_steps, same_text};
    proof {
        reveal_strlit("Linux"); reveal_strlit("Darwin"); reveal_strlit("arm64");
        reveal_strlit("aarch64"); reveal_strlit("x86_64"); reveal_strlit("other");
        assert("Linux"@ != "Darwin"@) by { assert("Linux"@.len() != "Darwin"@.len()); }
        assert("x86_64"@ != "aarch64"@) by { assert("x86_64"@.len() != "aarch64"@.len()); }
        assert("x86_64"@ != "arm64"@) by { assert("x86_64"@.len() != "arm64"@.len()); }
        assert("other"@ != "Darwin"@) by { assert("other"@.len() != "Darwin"@.len()); }
        assert("other"@ != "Linux"@) by { assert("other"@[0] != "Linux"@[0]); }
    }
    expect(same_text(launcher_platform("Darwin","arm64").unwrap(), "macos-aarch64"));
    expect(same_text(launcher_platform("Darwin","aarch64").unwrap(), "macos-aarch64"));
    expect(same_text(launcher_platform("Darwin","x86_64").unwrap(), "macos-x86_64"));
    expect(same_text(launcher_platform("Linux","arm64").unwrap(), "linux-aarch64"));
    expect(same_text(launcher_platform("Linux","aarch64").unwrap(), "linux-aarch64"));
    expect(same_text(launcher_platform("Linux","x86_64").unwrap(), "linux-x86_64"));
    expect(launcher_platform("other","arm64").is_none());
    let install = launcher_steps(true);
    expect(same_text(install[0], "verify_lock") && same_text(install[1], "prepare_installer")
        && same_text(install[2], "install_tools"));
    let adopt = launcher_steps(false);
    expect(same_text(adopt[0], "prepare_installer") && same_text(adopt[1], "adopt_manifest")
        && same_text(adopt[2], "install_tools"));
}

struct PhaseProbe {
    log: Vec<(u8,Result<bool,u8>)>,
    preserve: u8,
    fail: u8,
}

impl policy::Transaction<u8,u8> for PhaseProbe {
    closed spec fn observations(&self) -> Seq<(u8,Result<bool,u8>)> { self.log@ }
    fn apply(&mut self, stage: u8) -> (result: Result<bool,u8>)
    {
        let result = if stage == self.fail { Err(stage) } else { Ok(stage != self.preserve) };
        self.log.push((stage,result));
        result
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn transaction_stage_plans_preserve_first_false_and_error() {
    use policy::{PackageStep::*,StageStep,DiscardStep};
    let p = policy::package_steps();
    expect(matches!(p[0],Clean) && matches!(p[1],Commit) && matches!(p[2],Rename));
    let s = policy::stage_steps();
    expect(matches!(s[0],StageStep::MarkPublishing) && matches!(s[1],StageStep::PublishEntries)
        && matches!(s[2],StageStep::MarkPrepared) && matches!(s[3],StageStep::Release));
    let d = policy::discard_steps();
    expect(matches!(d[0],DiscardStep::DirectoryAge) && matches!(d[1],DiscardStep::Lease)
        && matches!(d[2],DiscardStep::Owner) && matches!(d[3],DiscardStep::Inventory)
        && matches!(d[4],DiscardStep::RemoveFiles) && matches!(d[5],DiscardStep::RemoveMarker)
        && matches!(d[6],DiscardStep::RemoveDirectory));

}

proof fn observed_step<S,E>(steps: Seq<S>, trace: Seq<(S,Result<bool,E>)>, start: int, n: int, i: int)
    requires policy::accepted_prefix(steps,trace,start,n), 0 <= i < n,
    ensures trace[start+i] == (steps[i],Ok::<bool,E>(true)),
{}
/// A failure/preservation in the first four reclaim observations cannot remove anything.
fn reclamation_stops_before_unapproved_deletion<E,T:policy::Transaction<policy::DiscardStep,E>>(transaction:&mut T) {
    let ghost start = transaction.observations().len() as int;
    let steps = policy::discard_steps();
    let result = policy::run_transaction(&steps,transaction);
    let ghost trace = transaction.observations();
    proof {
        if trace.len() > start+4 {
            assert(policy::accepted_prefix(steps@,trace,start,4));
            observed_step(steps@,trace,start,4,0);
            assert(trace[start] == (policy::DiscardStep::DirectoryAge, Ok::<bool,E>(true)));
            observed_step(steps@,trace,start,4,1);
            assert(trace[start+1] == (policy::DiscardStep::Lease, Ok::<bool,E>(true)));
            observed_step(steps@,trace,start,4,2);
            assert(trace[start+2] == (policy::DiscardStep::Owner, Ok::<bool,E>(true)));
            observed_step(steps@,trace,start,4,3);
            assert(trace[start+3] == (policy::DiscardStep::Inventory, Ok::<bool,E>(true)));
        }
        if result == Ok::<bool,E>(true) {
            assert(trace.len() == start+7);
            observed_step(steps@,trace,start,7,4);
            assert(trace[start+4] == (policy::DiscardStep::RemoveFiles, Ok::<bool,E>(true)));
            observed_step(steps@,trace,start,7,5);
            assert(trace[start+5] == (policy::DiscardStep::RemoveMarker, Ok::<bool,E>(true)));
            observed_step(steps@,trace,start,7,6);
            assert(trace[start+6] == (policy::DiscardStep::RemoveDirectory, Ok::<bool,E>(true)));
        }
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn shell_decisions_use_raw_words_and_verified_observations() {
    use policy::{HashTool,IntegrityStep,LauncherSource,LauncherOption};
    proof { reveal_strlit("--host-root"); reveal_strlit("--tool"); reveal_strlit("--replace"); reveal_strlit("");
        assert(""@.len() != "--host-root"@.len()); assert(""@.len() != "--tool"@.len());
        assert(""@.len() != "--replace"@.len()); }
    expect(matches!(policy::launcher_word("--host-root"),LauncherOption::Host));
    expect(matches!(policy::launcher_word("--tool"),LauncherOption::Tool));
    expect(matches!(policy::launcher_word("--replace"),LauncherOption::Replace));
    expect(matches!(policy::launcher_word(""),LauncherOption::Unknown));
    expect(matches!(policy::hash_tool(true,true),HashTool::Sha256sum));
    expect(matches!(policy::hash_tool(true,false),HashTool::Sha256sum));
    expect(matches!(policy::hash_tool(false,true),HashTool::Shasum));
    expect(matches!(policy::hash_tool(false,false),HashTool::Missing));
    expect(matches!(policy::launcher_source(true),LauncherSource::Directory));
    expect(matches!(policy::launcher_source(false),LauncherSource::Https));
    let (replace,defaults)=policy::adopt_arguments(true,true); expect(replace && !defaults);
    let (replace,defaults)=policy::adopt_arguments(false,false); expect(!replace && defaults);
    let steps=policy::integrity_steps();
    expect(matches!(steps[0],IntegrityStep::Regular) && matches!(steps[1],IntegrityStep::Size)
        && matches!(steps[2],IntegrityStep::Digest));
    expect(policy::allowed_name_byte(45)); expect(!policy::allowed_name_byte(47));
    expect(!policy::allowed_name_byte(255));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn missing_values_follow_the_complete_original_option_stream() {
    let argv = ["cmd".to_owned(), "--replace".to_owned(), "--tool".to_owned(),
        "--replace".to_owned(), "--replace".to_owned()];
    proof {
        reveal_strlit("--replace"); reveal_strlit("--tool");
        assert("--replace"@.len() != "--tool"@.len());
    }
    let words = policy::option_words(&argv);
    match words {
        Ok(entries) => {
            assert(policy::follows(argv@,entries@,argv.len() as int));
            expect(entries.len() > 0);
            expect(entries[0].key == 1 && entries[0].value.is_none());
        }
        Err(_) => { expect(false); }
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn destination_checks_preserve_the_fresh_backup_decision() {
    use policy::prepare_destination;
    let missing = prepare_destination(false, || false, || 7u8,
        || -> (r: Result<bool, u8>) ensures r == Ok::<bool,u8>(true) { Ok(true) });
    expect(matches!(missing, Ok(true)));
    let regular = prepare_destination(true,
        || -> (file: bool) ensures file { true }, || 7u8,
        || -> (r: Result<bool, u8>) ensures r == Ok::<bool,u8>(false) { Ok(false) });
    expect(matches!(regular, Ok(false)));
    let directory = prepare_destination(true,
        || -> (file: bool) ensures !file { false },
        || -> (reason: u8) ensures reason == 7 { 7u8 }, || Ok(true));
    expect(matches!(directory, Err(7)));
    let denied = prepare_destination(true,
        || -> (file: bool) ensures file { true }, || 7u8,
        || -> (r: Result<bool, u8>) ensures r == Err::<bool,u8>(9) { Err(9u8) });
    expect(matches!(denied, Err(9)));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn installation_replacement_and_reuse_boundaries() {
    use policy::{compare_adoption, reuse_payload, same_adoption_contents};
    expect(!compare_adoption(false, false));
    expect(!compare_adoption(true, true));
    expect(compare_adoption(true, false));
    let old: &[u8] = &[1, 2];
    let matching: &[u8] = &[1, 2];
    let different: &[u8] = &[1, 3];
    let shorter: &[u8] = &[1];
    expect(same_adoption_contents(old, matching));
    expect(!same_adoption_contents(old, different));
    assert(old@.len() == 2);
    assert(shorter@.len() == 1);
    expect(!same_adoption_contents(old, shorter));
    expect(!reuse_payload(None));
    assert((0o644u32 & 0o111u32) == 0) by (bit_vector);
    assert((0o100u32 & 0o111u32) == 0o100u32) by (bit_vector);
    assert((0o010u32 & 0o111u32) == 0o010u32) by (bit_vector);
    assert((0o001u32 & 0o111u32) == 0o001u32) by (bit_vector);
    expect(!reuse_payload(Some(0o644)));
    expect(reuse_payload(Some(0o100)));
    expect(reuse_payload(Some(0o010)));
    expect(reuse_payload(Some(0o001)));
}

#[cfg(verus_keep_ghost)]
use policy::mise_install::{TrapEvent,TrapSystem,restore_traps};
#[cfg(not(verus_keep_ghost))]
use chrono_distribution::mise_install::{TrapEvent,TrapSystem,restore_traps};

#[cfg(verus_keep_ghost)]
use policy::mise_install::FixedInstall;
#[cfg(not(verus_keep_ghost))]
use chrono_distribution::mise_install::FixedInstall;

struct Components {
    stop:u8,
    calls:Vec<(u8,Result<String,u8>)>,
    output:Vec<(String,Result<(),u8>)>,
}

impl FixedInstall<u8,u8> for Components {
    closed spec fn installs(&self) -> Seq<(u8,Result<String,u8>)> { self.calls@ }
    closed spec fn writes(&self) -> Seq<(Seq<char>,Result<(),u8>)> {
        self.output@.map_values(|pair:(String,Result<(),u8>)| (pair.0@,pair.1))
    }

    fn install_one(&mut self,item:&u8) -> Result<String,u8> {
        let line = match *item { 1 => "A=a\n", 2 => "B=b\n", _ => "C=c\n" };
        let result = if *item == self.stop { Err(37) } else { Ok(line.to_string()) };
        self.calls.push((*item,result.clone()));
        result
    }

    fn append_rows(&mut self,rows:&str) -> Result<(),u8> {
        self.output.push((rows.to_string(),Err(23)));
        assert(self.writes() =~= old(self).writes().push((rows@,Err(23))));
        Err(23)
    }
}

struct SignalProbe {
    log: Vec<TrapEvent<i32,u8>>,
    fail_read: i32,
    fail_set: i32,
    ignore: i32,
}

impl TrapSystem<i32,u8> for SignalProbe {
    closed spec fn events(&self) -> Seq<TrapEvent<i32,u8>> { self.log@ }

    fn read_action(&mut self, signal:i32) -> Result<(i32,usize),u8> {
        let result = if signal == self.fail_read { Err(7) }
            else { Ok((!signal,if signal == self.ignore { 1usize } else { 0usize })) };
        self.log.push(TrapEvent::Read(signal,result));
        result
    }

    fn set_handler(&mut self, signal:i32) -> Result<(),u8> {
        let result = if signal == self.fail_set { Err(9) } else { Ok(()) };
        self.log.push(TrapEvent::Set(signal,result));
        result
    }

    fn restore_action(&mut self, signal:i32, previous:i32) -> bool {
        self.log.push(TrapEvent::Restore(signal,previous));
        false
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn startup_failure_precedes_plain_install_and_keeps_the_first_error() {
    #[cfg(verus_keep_ghost)]
    use policy::mise_install::{startup,guarded_install};
    #[cfg(not(verus_keep_ghost))]
    use chrono_distribution::mise_install::{startup,guarded_install};
    let denied=startup(Some(17u8),0,|code:u8| -> (r:Result<(),u8>) ensures r == Err::<(),u8>(code) { Err(code) });
    expect(matches!(denied,Err(17)));
    let direct=startup(None::<u8>,0,|_:u8| -> Result<(),u8> { Err(17) });
    expect(matches!(direct,Ok(true)));
    let (guard,res)=guarded_install(true,
        || -> (r:Result<u8,u8>) ensures r == Err::<u8,u8>(9) { Err(9) },
        || -> (r:Result<(),u8>) ensures r == Err::<(),u8>(23) { Err(23) });
    expect(guard.is_none() && matches!(res,Err(9)));
    let (guard,res)=guarded_install(true,
        || -> (r:Result<u8,u8>) ensures r == Ok::<u8,u8>(7) { Ok(7) },
        || -> (r:Result<(),u8>) ensures r == Err::<(),u8>(23) { Err(23) });
    expect(matches!(guard,Some(7)) && matches!(res,Err(23)));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn failed_restores_do_not_skip_earlier_actions() {
    let mut io = SignalProbe { log:Vec::new(), fail_read:0, fail_set:0, ignore:0 };
    let mut saved = Vec::new();
    saved.push((1,17));
    saved.push((2,23));
    saved.push((15,42));
    restore_traps(&mut io,&mut saved);
    proof { reveal_with_fuel(policy::mise_install::unwound,4); }
    expect(saved.is_empty() && io.log.len() == 3);
    expect(matches!(io.log[0],TrapEvent::Restore(15,42)));
    expect(matches!(io.log[1],TrapEvent::Restore(2,23)));
    expect(matches!(io.log[2],TrapEvent::Restore(1,17)));
}

struct RenameFailure {
    forward: Vec<(usize, Result<(), u8>)>,
    backward: Vec<usize>,
    saved: Vec<usize>,
    errors: Vec<u8>,
}

impl policy::InstallPublication<usize, u8> for RenameFailure {
    closed spec fn placements(&self) -> Seq<(usize, Result<(), u8>)> { self.forward@ }
    closed spec fn reversals(&self) -> Seq<usize> { self.backward@ }
    closed spec fn recovery_errors(&self) -> Seq<u8> { self.errors@ }

    fn prepare(&mut self, index: usize) -> Result<(usize, bool), u8> {
        Ok((index, true))
    }

    fn save(&mut self, _index: usize, destination: &usize) -> Result<usize, u8> {
        self.saved.push(*destination);
        Ok(*destination)
    }

    fn place(&mut self, index: usize, _destination: &usize) -> (result: Result<(), u8>) {
        let result = if index == 1 { Err(23) } else { Ok(()) };
        self.forward.push((index, result));
        result
    }

    fn clear(&mut self, index: usize, _destination: &usize) -> Result<(), u8> {
        self.backward.push(index);
        Ok(())
    }

    fn restore(&mut self, index: usize, backup: &usize, destination: &usize) -> Result<(), u8> {
        if index != 1 && *backup == *destination && index == *destination {
            if !self.saved.is_empty() && self.saved[0] == *backup {
                self.saved.remove(0);
                return Ok(());
            }
        }
        self.errors.push(42);
        Err(42)
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn install_publication_reverses_after_the_first_failure() {
    let mut fs = RenameFailure { forward: Vec::new(), backward: Vec::new(), saved: Vec::new(), errors: Vec::new() };
    let result = policy::publish_install(&mut fs, 3);
    match result {
        Ok(_) => expect(fs.forward.len() == 3 && fs.backward.len() == 0),
        Err((original, recovery)) => {
            expect(fs.backward.len() == fs.forward.len());
            if fs.forward.len() == 2 && matches!(fs.forward[1].1, Err(error) if error == 23) {
                expect(original == 23);
                expect(fs.backward[0] == 1);
                expect(fs.backward[1] == 0);
            }
            expect(recovery.len() == fs.errors.len());
        },
    }
}

#[cfg(verus_keep_ghost)]
fn report_observations<R,E,W: cli::ReportOutput<R,E>>(command: Result<R,E>, writer: &mut W) {
    let ghost start = writer.steps().len() as int;
    let ghost input = command;
    let result = cli::publish(command, writer);
    proof {
        let events = writer.steps();
        match input {
            Err(e) => { assert(events.len() == start && result == Result::<(),E>::Err(e)); }
            Ok(value) => {
                assert(start < events.len());
                match events[start] {
                    cli::OutputStep::Write(written, response) => {
                        assert(written == value);
                        match response {
                            Err(_) => { assert(events.len() == start + 1 && result == response); }
                            Ok(()) => {
                                assert(events.len() == start + 2);
                                assert(events[start + 1] == cli::OutputStep::<R,E>::Flush(result));
                            }
                        }
                    }
                    cli::OutputStep::Flush(_) => { assert(false); }
                }
            }
        }
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn locked_installer_requires_the_selected_platform_and_exact_asset() {
    use policy::{admit_install_platform, InstallerIdentity, InstallError};
    let version = "v1".to_string();
    let other_version = "v2".to_string();
    let file = "chrono-distribution-test".to_string();
    let other_file = "different-test".to_string();
    let digest = "a".to_string();
    let other_digest = "b".to_string();
    proof {
        reveal_strlit("v1"); reveal_strlit("v2");
        reveal_strlit("chrono-distribution-test"); reveal_strlit("different-test");
        reveal_strlit("a"); reveal_strlit("b");
        assert(version@[1] != other_version@[1]);
        assert(file@[0] != other_file@[0]);
        assert(digest@[0] != other_digest@[0]);
    }
    let locked = InstallerIdentity { file: &file, digest: &digest, size: 4 };
    let observed = Some((7u8, Some(locked)));
    expect(matches!(admit_install_platform(&version, &version, locked, observed), Ok(7)));
    expect(matches!(admit_install_platform::<u8>(&version, &other_version, locked, None),
        Err(InstallError::Version)));
    expect(matches!(admit_install_platform::<u8>(&version, &version, locked, None),
        Err(InstallError::Platform)));
    expect(matches!(admit_install_platform(&version, &version, locked, Some((7u8, None))),
        Err(InstallError::Installer)));
    let renamed = InstallerIdentity { file: &other_file, digest: &digest, size: 4 };
    let changed = InstallerIdentity { file: &file, digest: &other_digest, size: 4 };
    let resized = InstallerIdentity { file: &file, digest: &digest, size: 5 };
    expect(matches!(admit_install_platform(&version, &version, renamed, observed), Err(InstallError::Installer)));
    expect(matches!(admit_install_platform(&version, &version, changed, observed), Err(InstallError::Installer)));
    expect(matches!(admit_install_platform(&version, &version, resized, observed), Err(InstallError::Installer)));
}

#[cfg(verus_keep_ghost)]
fn launch_only_forwards_the_tail(words: &[String])
    requires words.len() > 0, words@[0]@ == "launch-release-v1"@,
{
    let result = cli::dispatch(words,
        |_: &[String]| 0usize,
        |_: &[String]| 0usize,
        |tail: &[String]| -> (n:usize) ensures n == tail@.len() { tail.len() },
        |_: &[String]| 0usize,
        |_: &[String]| 0usize,
    );
    assert(result == words@.len() - 1);
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn cli_arguments_and_exit_preserve_the_actual_error() {
    expect(matches!(cli::argument::<u8,u8>(0, Ok(7)), Ok(None)));
    expect(matches!(cli::argument::<u8,u8>(3, Ok(7)), Ok(Some(7))));
    expect(matches!(cli::argument::<u8,u8>(0, Err(9)), Err(0)));
    expect(matches!(cli::argument::<u8,u8>(3, Err(9)), Err(3)));
    let (code, detail) = cli::terminal::<u8>(Ok(()));
    expect(code == 0 && detail.is_none());
    let (code, detail) = cli::terminal::<u8>(Err(cli::Failure::Argument(3)));
    expect(code == 2 && match detail { Some(cli::Failure::Argument(i)) => i == 3, _ => false });
    let (code, detail) = cli::terminal(Err(cli::Failure::Distribution(9u8)));
    expect(code == 1 && match detail { Some(cli::Failure::Distribution(e)) => e == 9, _ => false });
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn release_header_rejects_each_invalid_field() {
    let schema = "chrono-release/v1".as_bytes();
    let id = [97u8; 40];
    let short = [97u8; 39];
    let long = [48u8; 41];
    let mut upper = id;
    upper[39] = 70;
    proof {
        reveal_strlit("chrono-release/v1");
        reveal_strlit("");
        assert(!policy::hex_digit(upper@[39]));
        assert(!(forall|i: int| 0 <= i < upper.len() ==> policy::hex_digit(#[trigger] upper[i])));
    }
    expect(policy::valid_release_header(schema, &id, &id, 1));
    expect(!policy::valid_release_header("".as_bytes(), &id, &id, 1));
    expect(!policy::valid_release_header(schema, &short, &id, 1));
    expect(!policy::valid_release_header(schema, &upper, &id, 1));
    expect(!policy::valid_release_header(schema, &id, &long, 1));
    expect(!policy::valid_release_header(schema, &id, &upper, 1));
    expect(!policy::valid_release_header(schema, &id, &id, 0));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn all_platforms_must_publish_the_same_member_names() {
    let a = "a".to_string();
    let b = "b".to_string();
    let other_b = "b".to_string();
    let c = "c".to_string();
    proof {
        reveal_strlit("b");
        reveal_strlit("c");
        assert(b@[0] != c@[0]);
    }
    expect(policy::same_platform_members(&[&a, &b], &[&a, &other_b]));
    expect(!policy::same_platform_members(&[&a, &b], &[&a]));
    expect(!policy::same_platform_members(&[&a], &[&a, &b]));
    expect(!policy::same_platform_members(&[&a, &b], &[&a, &c]));
}

/// For any real adapter, distinguish a failure during rename from an earlier
/// write failure and require the exact identities in a successful receipt.
fn publication_results_follow_the_last_completed_step<P: policy::Publication<u8, u8>>(
    output: &mut P,
)
{
    let ghost start = output.steps().len() as int;
    let result = policy::publish_assembly(output);
    proof {
        let steps = output.steps();
        if steps.len() == start + 1 && steps[start] == policy::PublicationStep::<u8,u8>::Manifest(Err(7u8)) {
            assert(result == Err::<(u8,u8),u8>(7u8));
        }
        if steps.len() == start + 2 && steps[start + 1] == policy::PublicationStep::<u8,u8>::Launcher(Err(13u8)) {
            assert(steps[start] matches policy::PublicationStep::Manifest(Ok(_)));
            assert(result == Err::<(u8,u8),u8>(13u8));
        }
        if steps.len() == start + 3 {
            assert(steps[start] matches policy::PublicationStep::Manifest(Ok(_)));
            assert(steps[start + 1] matches policy::PublicationStep::Launcher(Ok(_)));
            if steps[start + 2] == policy::PublicationStep::<u8,u8>::Rename(Err(23u8)) {
                assert(result == Err::<(u8,u8),u8>(23u8));
            }
            if steps[start] == policy::PublicationStep::<u8,u8>::Manifest(Ok(4u8))
                && steps[start + 1] == policy::PublicationStep::<u8,u8>::Launcher(Ok(9u8))
                && (steps[start + 2] matches policy::PublicationStep::Rename(Ok(_))) {
                assert(result == Ok::<(u8,u8),u8>((4u8,9u8)));
            }
        }
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn occupied_platforms_are_rejected() {
    let mut platforms = std::collections::BTreeMap::<u64, u8>::new();
    expect(policy::platform_available(&platforms, &2));
    platforms.insert(2, 7);
    expect(!policy::platform_available(&platforms, &2));
    expect(policy::platform_available(&platforms, &3));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn platform_admission_keeps_the_first_table_and_the_original_error() {
    let mut map = std::collections::BTreeMap::<u64,u8>::new();
    let failed = policy::accept_platform(&mut map, 2u64,
        || -> (r:Result<u8,u8>) ensures r == Err::<u8,u8>(9) { Err(9) });
    expect(matches!(failed, Err(9)));
    let stored = policy::accept_platform(&mut map, 2u64,
        || -> (r:Result<u8,u8>) ensures r == Ok::<u8,u8>(17) { Ok(17) });
    expect(matches!(stored, Ok(None)));
    assert(map@.contains_key(2u64));
    assert(map@[2u64] == 17);
    let again = policy::accept_platform(&mut map, 2u64, || Ok::<u8,u8>(23));
    expect(matches!(again, Ok(Some(2))));
    assert(map@[2u64] == 17);
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn dispatch_uses_each_exact_declaration_in_lock_order() {
    use policy::{dispatch_plan, record_protocol, ReleaseProtocol::*};
    let mut native = Vec::new();
    proof {
        reveal_strlit("launch-release-v1");
        reveal_strlit("launch-release-v1x");
        vstd::utf8::encode_utf8_decode_utf8("launch-release-v1"@);
        vstd::utf8::encode_utf8_decode_utf8("launch-release-v1x"@);
        assert("launch-release-v1".spec_bytes() != "launch-release-v1x".spec_bytes());
    }
    record_protocol(&mut native, "a", Some("launch-release-v1".as_bytes()));
    record_protocol(&mut native, "b", None);
    record_protocol(&mut native, "c", Some("launch-release-v1x".as_bytes()));
    record_protocol(&mut native, "d", Some("launch-release-v1".as_bytes()));
    let (mode, keys) = dispatch_plan(false, &native, 4);
    expect(mode matches Mixed);
    expect(keys.len() == 2 && policy::same_text(keys[0],"a") && policy::same_text(keys[1],"d"));
    let (mode, keys) = dispatch_plan(false, &native, 2);
    expect(mode matches Native && keys.is_empty());
    let (mode, keys) = dispatch_plan(true, &native, 2);
    expect(mode matches Legacy && keys.is_empty());
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn registry_lines_keep_prefix_offsets_and_binding_target_rules() {
    #[cfg(verus_keep_ghost)]
    use policy::mise_install as install;
    #[cfg(not(verus_keep_ghost))]
    use chrono_distribution::mise_install as install;
    let lines = [".chrono-harness/bin/mise", ".chrono-harness/bin/alpha", "alpha"];
    proof {
        reveal_strlit(".chrono-harness/bin/");
        reveal_strlit(".chrono-harness/bin/mise");
        reveal_strlit(".chrono-harness/bin/alpha");
        reveal_strlit("alpha");
        vstd::string::is_ascii_spec_bytes(".chrono-harness/bin/");
        vstd::string::is_ascii_spec_bytes(".chrono-harness/bin/mise");
        vstd::string::is_ascii_spec_bytes(".chrono-harness/bin/alpha");
        vstd::string::is_ascii_spec_bytes("alpha");
    }
    let first = install::program_offset(lines[0]);
    let second = install::program_offset(lines[1]);
    let third = install::program_offset(lines[2]);
    expect(first == Some(20usize) && second == Some(20usize) && third == None);
    let vacant = install::bind_target(&[97u8], || -> (r:Option<bool>) ensures r == None { None });
    expect(vacant.is_ok());
    let regular = install::bind_target(&[97u8], || -> (r:Option<bool>) ensures r == Some(false) { Some(false) });
    expect(matches!(regular, Err(install::BindError::Occupied)));
    let invalid = install::bind_target(&[47u8], || -> Option<bool> { None });
    expect(matches!(invalid, Err(install::BindError::Invalid)));
}

/// One field at a time and simultaneous failures exercise both value and precedence.
#[cfg_attr(not(verus_keep_ghost), test)]
fn platform_assembly_preserves_source_and_first_error() {
    use policy::{admit_assembly_source, AssemblyError::*, AssemblySource};
    let v1 = "v1".to_string();
    let v2 = "v2".to_string();
    let c1 = "c1".to_string();
    let c2 = "c2".to_string();
    let t1 = "t1".to_string();
    let t2 = "t2".to_string();
    proof {
        reveal_strlit("v1");
        reveal_strlit("v2");
        assert(v1@[1] != v2@[1]);
        reveal_strlit("c1");
        reveal_strlit("c2");
        assert(c1@[1] != c2@[1]);
        reveal_strlit("t1");
        reveal_strlit("t2");
        assert(t1@[1] != t2@[1]);
    }
    let origin = AssemblySource { version: &v1, commit: &c1, tree: &t1 };
    let version = AssemblySource { version: &v2, commit: &c1, tree: &t1 };
    let commit = AssemblySource { version: &v1, commit: &c2, tree: &t1 };
    let tree = AssemblySource { version: &v1, commit: &c1, tree: &t2 };
    expect(admit_assembly_source(None, None, origin).is_ok());
    expect(admit_assembly_source(Some(&v1), Some(origin), origin).is_ok());
    expect(matches!(admit_assembly_source(Some(&v2), None, origin), Err(PromotionVersion)));
    expect(matches!(admit_assembly_source(None, Some(origin), version), Err(DifferentSource)));
    expect(matches!(admit_assembly_source(None, Some(origin), commit), Err(DifferentSource)));
    expect(matches!(admit_assembly_source(Some(&v1), Some(origin), tree), Err(DifferentSource)));
    expect(matches!(admit_assembly_source(Some(&v2), Some(origin), tree), Err(PromotionVersion)));
}

/// Independent consequences for a selected name missing twice, two distinct
/// unknown names, and a single available member with its exact lock destination.
proof fn selection_first_failure_and_exact_destination(
    first: String, second: String, available: Set<Seq<char>>,
    destinations: Map<Seq<char>, Seq<char>>, out: Result<(), policy::SelectionError>,
)
    requires first@ != second@, !available.contains(first@), !available.contains(second@),
    ensures
        policy::selection_outcome(seq![first, second, second], available, destinations, out)
            ==> out == Err::<(), _>(policy::SelectionError::Duplicate),
        policy::selection_outcome(seq![first, second], available, destinations, out)
            ==> out == Err::<(), _>(policy::SelectionError::Unknown(0)),
        policy::selection_outcome(seq![first], available.insert(first@), destinations, out)
            ==> out.is_ok()
            && destinations.dom() =~= set![first@]
            && destinations[first@] == ".chrono-harness/bin/"@ + first@,
{
    let repeated = seq![first, second, second];
    assert(repeated[1]@ == repeated[2]@);
    let distinct = seq![first, second];
    assert forall|a:int, b:int| 0 <= a < b < 2 implies distinct[a]@ != distinct[b]@ by {
        assert(a == 0 && b == 1);
    }
    let singleton = seq![first];
    if policy::selection_outcome(singleton, available.insert(first@), destinations, out) {
        assert(policy::different_names(singleton, 1));
        match out {
            Err(policy::SelectionError::Duplicate) => { assert(!policy::different_names(singleton,singleton.len() as int)); assert(false); },
            Err(policy::SelectionError::Unknown(i)) => {
                assert(i == 0 && singleton[0]@ == first@);
                assert(!available.insert(first@).contains(singleton[i as int]@));
                assert(available.insert(first@).contains(first@));
                assert(false);
            },
            Ok(()) => {},
        }
        assert(out.is_ok());
        assert(singleton[0]@ == first@);
        assert(destinations[first@] == ".chrono-harness/bin/"@ + first@);
        assert forall|k:Seq<char>| destinations.dom().contains(k) <==> k == first@ by {
            if destinations.dom().contains(k) {
                let i = choose|i: int| 0 <= i < 1 && (#[trigger] singleton[i])@ == k;
                assert(i == 0);
            } else if k == first@ { assert(singleton[0]@ == k); }
        }
        assert(destinations.dom() =~= set![first@]);
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn launcher_options_preserve_modes_and_first_failure() {
    use policy::{launcher_action, LauncherAction::*, LauncherOption, LauncherValue::*};
    expect(matches!(launcher_action(false, LauncherOption::Host, true, Missing), MissingHost));
    expect(matches!(launcher_action(true, LauncherOption::Host, true, Name), DuplicateHost));
    expect(matches!(launcher_action(false, LauncherOption::Host, false, Other), SetHost));
    expect(matches!(launcher_action(false, LauncherOption::Tool, false, Missing), InstallTool));
    expect(matches!(launcher_action(true, LauncherOption::Tool, false, Missing), MissingTool));
    expect(matches!(launcher_action(true, LauncherOption::Tool, false, Other), InvalidTool));
    expect(matches!(launcher_action(true, LauncherOption::Tool, false, Name), AddTool));
    expect(matches!(launcher_action(false, LauncherOption::Replace, true, Missing), InstallReplace));
    expect(matches!(launcher_action(true, LauncherOption::Replace, true, Missing), DuplicateReplace));
    expect(matches!(launcher_action(true, LauncherOption::Replace, false, Missing), SetReplace));
    expect(matches!(launcher_action(true, LauncherOption::Unknown, false, Name), Unknown));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn manifest_leaf_names_and_path_boundaries() {
    expect(policy::valid_name(&[0x41u8, 0x2du8, 0x30u8, 0x5fu8, 0x7au8, 0x2eu8, 0x74u8]));
    expect(policy::valid_name(&[0x2eu8, 0x2eu8, 0x2eu8]));
    expect(!policy::valid_name(&[]));
    expect(!policy::valid_name(&[0x2eu8]));
    expect(!policy::valid_name(&[0x2eu8, 0x2eu8]));
    expect(!policy::valid_name(&[0x61u8, 0x2fu8, 0x62u8]));
    expect(!policy::valid_name(&[255u8]));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn object_and_asset_hashes_are_exact_lowercase_hex() {
    let digest = [97u8; 64];
    let commit = [48u8; 40];
    expect(policy::valid_hex(&commit, 40));
    expect(!policy::valid_hex(&commit, 64));
    expect(policy::valid_asset_identity(&digest, 1));
    expect(!policy::valid_asset_identity(&digest, 0));
    let uppercase = [65u8; 64];
    let outside_hex = [103u8; 64];
    proof { assert(!policy::hex_digit(uppercase[0])); assert(!policy::hex_digit(outside_hex[0])); }
    expect(!policy::valid_asset_identity(&uppercase, 1));
    expect(!policy::valid_asset_identity(&outside_hex, 1));
}

struct Listing {
    rows: Vec<Result<(u8,policy::CleanupEntry),u8>>,
}

impl policy::StageEntries<u8,u8> for Listing {
    closed spec fn pending(&self) -> Seq<Result<(u8,policy::CleanupEntry),u8>> { self.rows@ }

    fn next(&mut self) -> (out: Option<Result<(u8,policy::CleanupEntry),u8>>) {
        if self.rows.is_empty() { return None; }
        let item = self.rows.remove(0);
        proof { assert(self.rows@ =~= old(self).rows@.drop_first()); }
        Some(item)
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn cleanup_inventory_preserves_order_and_does_not_read_past_a_stop() {
    use policy::CleanupEntry::{Marker, Preserve, Remove};
    let mut listing = Listing { rows: Vec::new() };
    listing.rows.push(Ok((4,Remove)));
    listing.rows.push(Ok((7,Marker)));
    listing.rows.push(Ok((3,Remove)));
    let mut files = Vec::new();
    proof { reveal_with_fuel(policy::inventory_result, 5); }
    let accepted = policy::inventory(&mut listing, &mut files);
    expect(matches!(accepted, Ok(true)));
    expect(files.len() == 2 && files[0] == 4 && files[1] == 3);
    expect(listing.rows.is_empty());

    listing.rows.push(Ok((2,Preserve)));
    listing.rows.push(Err(17));
    listing.rows.push(Ok((8,Remove)));
    let preserved = policy::inventory(&mut listing, &mut files);
    expect(matches!(preserved, Ok(false)));
    expect(listing.rows.len() == 2 && files.len() == 2);
    let error = policy::inventory(&mut listing, &mut files);
    expect(matches!(error, Err(17)));
    expect(listing.rows.len() == 1 && files.len() == 2);
}

struct Steps {
    items: Vec<policy::Observation<u8>>,
}

impl policy::MemberSource<u8> for Steps {
    closed spec fn pending(&self) -> Seq<policy::Observation<u8>> { self.items@ }

    fn next(&mut self) -> (out: Option<policy::Observation<u8>>) {
        if self.items.is_empty() { return None; }
        let first = self.items.remove(0);
        proof { assert(self.items@ =~= old(self).items@.drop_first()); }
        Some(first)
    }
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn text_precedes_observation_and_first_failure_wins() {
    use policy::MemberError;
    use policy::Observation;
    let mut src = Steps { items: Vec::new() };
    src.items.push(Observation::Symlink);
    src.items.push(Observation::Io(20));
    let bad = policy::check_member(&[65, 92], &mut src);
    expect(matches!(bad, Err(MemberError::InvalidPath)));
    expect(src.items.len() == 2);
    proof { reveal_with_fuel(policy::first_error, 4); }
    let link = policy::check_member(&[65], &mut src);
    expect(matches!(link, Err(MemberError::Symlink)));

    let mut src = Steps { items: Vec::new() };
    src.items.push(Observation::Present);
    src.items.push(Observation::Missing);
    let accepted = policy::check_member(&[65, 47, 66], &mut src);
    expect(accepted.is_ok());

    let mut src = Steps { items: Vec::new() };
    src.items.push(Observation::Io(20));
    src.items.push(Observation::InvalidComponent);
    let io = policy::check_member(&[65], &mut src);
    expect(matches!(io, Err(MemberError::Io(20))));
}
#[cfg_attr(not(verus_keep_ghost), test)]
fn cleanup_names_require_the_original_stage_and_member_alphabets() {
    use policy::{valid_stage_id, removable_stage_member};
    let good = [48u8; 16];
    expect(valid_stage_id(&good));
    expect(!valid_stage_id(&[48u8; 15]));
    expect(!valid_stage_id(&[48u8; 17]));
    let mut bad = good;
    bad[15] = 95;
    let rejected = valid_stage_id(&bad);
    assert(bad@[15] == 95);
    expect(!rejected);
    bad[15] = 255;
    let rejected = valid_stage_id(&bad);
    assert(bad@[15] == 255);
    expect(!rejected);
    expect(removable_stage_member(true, true, None));
    expect(!removable_stage_member(false, true, None));
    expect(!removable_stage_member(true, false, None));
    expect(!removable_stage_member(true, false, Some(&[])));
    expect(removable_stage_member(true, false, Some(&[48, 57])));
    expect(!removable_stage_member(false, false, Some(&[48, 57])));
    expect(!removable_stage_member(true, false, Some(&[48, 58])));
    expect(!removable_stage_member(true, false, Some(&[47, 57])));
    expect(!removable_stage_member(true, false, Some(&[48, 200])));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn stage_lease_requires_the_actual_acquired_file() {
    use policy::{StageLock,retain_stage_lease};
    let mut held: Option<u8> = None;
    let busy = retain_stage_lease::<u8,u8>(&mut held,StageLock::Busy);
    expect(matches!(busy,Ok(false)) && held.is_none());
    let failed = retain_stage_lease(&mut held,StageLock::Failed(17u8));
    expect(matches!(failed,Err(17)) && held.is_none());
    let acquired = retain_stage_lease::<u8,u8>(&mut held,StageLock::Acquired(9));
    expect(matches!(acquired,Ok(true)) && matches!(held,Some(9)));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn install_marker_and_expiry_boundaries() {
    expect(policy::same_install_file(true, 3, 5, true, 3, 5));
    expect(!policy::same_install_file(true, 3, 5, true, 3, 6));
    expect(!policy::same_install_file(true, 3, 5, true, 6, 5));
    expect(!policy::same_install_file(false, 3, 5, true, 3, 5));
    expect(!policy::same_install_file(true, 3, 5, false, 3, 5));
    expect(!policy::install_stage_expired(5, None));
    expect(!policy::install_stage_expired(5, Some(4)));
    expect(policy::install_stage_expired(5, Some(5)));
}

#[cfg_attr(not(verus_keep_ghost), test)]
fn measured_asset_requires_both_digest_and_size() {
    let original = "0123".to_owned();
    let different = "0124".to_owned();
    proof {
        reveal_strlit("0123");
        reveal_strlit("0124");
        assert(original@[3] != different@[3]);
    }
    expect(policy::matches_observed_asset(&original, 10, &original, 10));
    expect(!policy::matches_observed_asset(&original, 10, &different, 10));
    expect(!policy::matches_observed_asset(&original, 10, &original, 11));
    expect(!policy::matches_observed_asset(&original, 10, &different, 11));
}

}

#[cfg(not(verus_keep_ghost))]
#[test]
fn original_word_pairs_and_transaction_returns_are_observable() {
    let words = ["cmd", "--replace", "--tool", "--replace", "--replace"].map(str::to_owned);
    let parsed = policy::option_words(&words).unwrap();
    assert_eq!(
        parsed.iter().map(|w| (w.key, w.value)).collect::<Vec<_>>(),
        [(1, None), (2, Some(3)), (4, None)]
    );
    assert!(matches!(
        policy::option_words(&["cmd".into(), "--replace".into(), "--tool".into()]),
        Err(2)
    ));
    use policy::Destination;
    assert!(matches!(
        policy::destination(b".chrono-harness/bin/tool", true),
        Destination::Accepted
    ));
    assert!(matches!(
        policy::destination(b".chrono-harness/bin/tool", false),
        Destination::Duplicate
    ));
    assert!(matches!(
        policy::destination(b".chrono-harness/bin/..", true),
        Destination::Name
    ));
    assert!(matches!(
        policy::destination(b".chrono-harness/bin", true),
        Destination::Prefix
    ));
    for (preserve, fail, expected, count) in
        [(2, 3, Ok(false), 2), (3, 2, Err(2), 2), (4, 5, Ok(true), 3)]
    {
        let mut probe = PhaseProbe {
            log: Vec::new(),
            preserve,
            fail,
        };
        assert_eq!(policy::run_transaction(&[1, 2, 3], &mut probe), expected);
        assert_eq!(probe.log.len(), count);
        assert_eq!(probe.log.last().unwrap().1, expected);
    }
}

#[cfg(not(verus_keep_ghost))]
fn pinned_release_verifier(workflow: &str) -> Option<String> {
    let prefix = "        uses: chrono-harness/chrono-harness-host-release@";
    let mut used = None;
    let mut projected = String::with_capacity(workflow.len());
    for line in workflow.split_inclusive('\n') {
        let Some(reference) = line.strip_prefix(prefix) else {
            projected.push_str(line);
            continue;
        };
        let sha = reference.strip_suffix('\n')?;
        if sha.len() != 40
            || !sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || sha.bytes().all(|b| b == b'0')
            || used.is_some_and(|other| other != sha)
        {
            return None;
        }
        used = Some(sha);
        projected.push_str(prefix);
        projected.push_str("PINNED\n");
    }
    used.map(|_| projected)
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn installed_roadmap_and_setup_match_the_rendered_host() {
    use sha2::{Digest, Sha256};
    let sha256 = |bytes: &[u8]| hex::encode(Sha256::digest(bytes));
    let (roadmap, workflow, installer, maintenance) = deployed_host_inputs();
    assert!(matches_host_template(
        &sha256(roadmap.as_bytes()),
        &sha256(
            pinned_release_verifier(workflow)
                .expect("two consistent fixed release verifier references")
                .as_bytes()
        ),
        &sha256(installer.as_bytes()),
        &sha256(maintenance.as_bytes()),
    ));
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn report_preserves_business_write_and_flush_failures() {
    #[derive(Default)]
    struct Writer {
        write_error: Option<u8>,
        flush_error: Option<u8>,
        reports: Vec<u8>,
        flushes: usize,
    }
    impl cli::ReportOutput<u8, u8> for Writer {
        fn write(&mut self, value: u8) -> Result<(), u8> {
            self.reports.push(value);
            self.write_error.map_or(Ok(()), Err)
        }
        fn flush(&mut self) -> Result<(), u8> {
            self.flushes += 1;
            self.flush_error.map_or(Ok(()), Err)
        }
    }
    for (command, write_error, flush_error, result, reports, flushes) in [
        (Err(8), Some(3), Some(4), Err(8), vec![], 0),
        (Ok(7), Some(3), Some(4), Err(3), vec![7], 0),
        (Ok(7), None, Some(4), Err(4), vec![7], 1),
        (Ok(7), None, None, Ok(()), vec![7], 1),
    ] {
        let mut writer = Writer {
            write_error,
            flush_error,
            ..Writer::default()
        };
        assert_eq!(cli::publish(command, &mut writer), result);
        assert_eq!((writer.reports, writer.flushes), (reports, flushes));
    }
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn failed_install_restore_is_reported_without_skipping_the_older_backup() {
    let mut fs = RenameFailure {
        forward: Vec::new(),
        backward: Vec::new(),
        saved: Vec::new(),
        errors: Vec::new(),
    };
    let result = policy::publish_install(&mut fs, 3);
    assert_eq!(fs.forward, [(0, Ok(())), (1, Err(23))]);
    assert_eq!(fs.backward, [1, 0]);
    assert_eq!(fs.saved, [1]);
    assert_eq!(result, Err((23, vec![42])));
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn native_check_passes_cargo_library_to_the_compiler_source_check() {
    let (entry, declaration) = deployed_native_check();
    assert!(entry.contains("component-check-v1"));
    let request: serde_json::Value = serde_json::from_str(declaration).unwrap();
    assert_eq!(request["product"], "crates/distribution/Cargo.toml");
    let sources: Vec<_> = request["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| source.as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        ["src/asset_identity.rs", "src/lib.rs", "src/staging.rs",]
    );
}

#[cfg(test)]
#[test]
fn external_http_release_requires_ownership_and_the_platform_url() {
    assert!(policy::managed_member(true, false, "same", "same"));
    assert!(!policy::managed_member(false, false, "same", "same"));
    assert!(!policy::managed_member(true, true, "same", "same"));
    assert!(!policy::managed_member(true, false, "different", "same"));
}
