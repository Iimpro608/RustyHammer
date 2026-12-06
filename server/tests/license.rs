use std::net::{IpAddr, Ipv4Addr};

use rh_server::license::{self, Decision, KeyRec, Keys, Limiter, Server, Signer, decide};
use rh_server::license_core::{self as core, Ask, KeyProblem, Lapse, code};

const T0: u64 = 1_780_000_000;

fn dev(n: u8) -> String {
    core::device_id(&[&format!("guid-{n}"), "1234abcd"])
}

fn key(n: u8) -> String {
    core::make_key(&[n, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 2, 4, 6])
}

fn keys_with(max: u32, until: Option<u64>) -> Keys {
    Keys { next: 2, keys: vec![KeyRec { id: 1, key: key(1), label: "проба".into(), devices_max: max, until: None, until_ts: until, revoked: None, created: T0, devices: vec![] }] }
}

fn ask(k: &str, d: &str) -> Ask {
    Ask { key: k.into(), device: d.into(), version: "test".into() }
}

fn signer() -> Signer {
    let doc = ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    Signer::from_pkcs8(doc.as_ref()).unwrap()
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rh_license_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn key_format_and_typos() {
    let k = key(9);
    assert_eq!(k.len(), 20);
    assert!(k.starts_with("RH-"));
    assert!(!k[3..].chars().any(|c| "01OI".contains(c)));
    assert_eq!(core::normalize(&k.to_lowercase().replace('-', " ")), Ok(k.clone()));
    assert_eq!(core::normalize(&k[3..].replace('-', "")), Ok(k.clone()));
    assert_eq!(core::normalize(""), Err(KeyProblem::Empty));
    assert_eq!(core::normalize("RH-ABC"), Err(KeyProblem::Length));
    let mut o = k.clone().into_bytes();
    o[4] = b'O';
    assert!(matches!(core::normalize(std::str::from_utf8(&o).unwrap()), Err(KeyProblem::Sign('O'))));
    // every single-sign change is caught by the check sign
    let body: Vec<u8> = k.bytes().filter(|&b| b != b'-').skip(2).collect();
    for i in 0..body.len() {
        for &c in core::ALPHABET {
            if c == body[i] {
                continue;
            }
            let mut b = body.clone();
            b[i] = c;
            assert_eq!(core::normalize(std::str::from_utf8(&b).unwrap()), Err(KeyProblem::Typo), "{i} {}", c as char);
        }
    }
    assert_eq!(core::tail(&k), k[15..].to_string());
}

#[test]
fn device_id_is_a_hash_of_all_parts() {
    let a = core::device_id(&["GUID-1", "0000abcd"]);
    assert_eq!(a.len(), 64);
    assert_eq!(a, core::device_id(&["guid-1", "0000ABCD"]));
    assert_ne!(a, core::device_id(&["guid-1", "0000abce"]));
    assert_ne!(a, core::device_id(&["guid-2", "0000abcd"]));
    assert!(!a.contains("guid"));
}

#[test]
fn signature_device_and_time() {
    let s = signer();
    let public = core::unhex(&s.public_hex()).unwrap();
    let mut keys = keys_with(1, None);
    let Decision::Permit(p) = decide(&mut keys, &ask(&key(1), &dev(1)), T0, 32) else { panic!() };
    assert_eq!(p.until, T0 + 32 * 3600);
    let (text, sig) = s.sign(&p);
    assert_eq!(core::check(&public, &text, &sig, &dev(1), T0 + 60, 0), Ok(p.clone()));
    // a changed byte, another server's key, another computer
    let forged = text.replace(&format!("\"until\":{}", p.until), &format!("\"until\":{}", p.until + 999_999));
    assert_ne!(forged, text);
    assert_eq!(core::check(&public, &forged, &sig, &dev(1), T0, 0), Err(Lapse::Forged));
    let other = core::unhex(&signer().public_hex()).unwrap();
    assert_eq!(core::check(&other, &text, &sig, &dev(1), T0, 0), Err(Lapse::Forged));
    assert_eq!(core::check(&public, &text, &sig, &dev(2), T0, 0), Err(Lapse::OtherDevice));
    // 32 hours, then not
    assert!(core::check(&public, &text, &sig, &dev(1), T0 + 32 * 3600 - 1, 0).is_ok());
    assert_eq!(core::check(&public, &text, &sig, &dev(1), T0 + 32 * 3600, 0), Err(Lapse::Expired));
    // the clock turned back past what was seen, or past the issue time
    assert_eq!(core::check(&public, &text, &sig, &dev(1), T0 + 3600, T0 + 3 * 3600 + 3601), Err(Lapse::ClockBack));
    assert!(core::check(&public, &text, &sig, &dev(1), T0 + 3600, T0 + 3600 + core::CLOCK_SLACK).is_ok());
    assert_eq!(core::check(&public, &text, &sig, &dev(1), T0 - core::CLOCK_SLACK - 1, 0), Err(Lapse::ClockBack));
}

#[test]
fn key_with_an_end_date() {
    let end = core::parse_until("2026-06-01").unwrap();
    assert_eq!(core::civil(end - 1), (2026, 6, 1));
    assert_eq!(core::parse_until("2026-02-30"), None);
    let s = signer();
    let public = core::unhex(&s.public_hex()).unwrap();
    let mut keys = keys_with(1, Some(end));
    let Decision::Permit(p) = decide(&mut keys, &ask(&key(1), &dev(1)), end - 3600, 32) else { panic!() };
    assert_eq!(p.until, end);
    let (text, sig) = s.sign(&p);
    assert_eq!(core::check(&public, &text, &sig, &dev(1), end, 0), Err(Lapse::KeyExpired));
    assert_eq!(decide(&mut keys, &ask(&key(1), &dev(1)), end, 32), Decision::Refuse { code: code::EXPIRED, devices: None });
}

#[test]
fn one_computer_revoke_and_free() {
    let mut keys = keys_with(1, None);
    assert!(matches!(decide(&mut keys, &ask(&key(1), &dev(1)), T0, 32), Decision::Permit(_)));
    // the same computer renews; another is refused
    assert!(matches!(decide(&mut keys, &ask(&key(1), &dev(1)), T0 + 10, 32), Decision::Permit(_)));
    assert_eq!(decide(&mut keys, &ask(&key(1), &dev(2)), T0 + 20, 32), Decision::Refuse { code: code::DEVICES, devices: Some(1) });
    assert_eq!(keys.keys[0].devices.len(), 1);
    assert_eq!(keys.keys[0].devices[0].last, T0 + 10);
    // freed: the next computer takes it
    keys.keys[0].devices.clear();
    assert!(matches!(decide(&mut keys, &ask(&key(1), &dev(2)), T0 + 30, 32), Decision::Permit(_)));
    assert_eq!(decide(&mut keys, &ask(&key(1), &dev(1)), T0 + 40, 32), Decision::Refuse { code: code::DEVICES, devices: Some(1) });
    // revoked: even the computer it is bound to
    keys.keys[0].revoked = Some(T0 + 50);
    assert_eq!(decide(&mut keys, &ask(&key(1), &dev(2)), T0 + 60, 32), Decision::Refuse { code: code::REVOKED, devices: None });
    // two computers when the key says so
    let mut two = keys_with(2, None);
    for d in [1, 2] {
        assert!(matches!(decide(&mut two, &ask(&key(1), &dev(d)), T0, 32), Decision::Permit(_)));
    }
    assert_eq!(decide(&mut two, &ask(&key(1), &dev(3)), T0, 32), Decision::Refuse { code: code::DEVICES, devices: Some(2) });
    assert_eq!(decide(&mut two, &ask(&key(2), &dev(3)), T0, 32), Decision::Refuse { code: code::UNKNOWN, devices: None });
    assert_eq!(decide(&mut two, &ask(&key(1), "not-a-hash"), T0, 32), Decision::Refuse { code: code::BAD, devices: None });
}

#[test]
fn tries_from_one_address_are_limited() {
    let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
    let mut l = Limiter::default();
    for i in 0..license::WRONG_TRIES {
        assert_eq!(l.allow(ip, T0 + i as u64 * 10), None);
        l.wrong(ip, T0 + i as u64 * 10);
    }
    assert!(l.allow(ip, T0 + 100).is_some());
    assert_eq!(l.allow(other, T0 + 100), None);
    assert_eq!(l.allow(ip, T0 + license::WRONG_WINDOW + 1), None);
    let mut l = Limiter::default();
    for _ in 0..license::PER_MINUTE {
        assert_eq!(l.allow(ip, T0), None);
    }
    assert_eq!(l.allow(ip, T0), Some(60));
    assert_eq!(l.allow(ip, T0 + 60), None);
    // tries sent side by side are counted before any is answered; a right one is given back
    let mut l = Limiter::default();
    for _ in 0..license::WRONG_TRIES {
        assert_eq!(l.take(ip, T0), None);
    }
    assert!(l.take(ip, T0).is_some());
    let mut l = Limiter::default();
    for _ in 0..license::WRONG_TRIES * 2 {
        assert_eq!(l.take(ip, T0), None);
        l.right(ip, T0);
    }
}

#[test]
fn server_answers_and_guessing_does_not_help() {
    let d = tmp("srv");
    let srv = Server::new(&d, signer(), 32);
    srv.store.with(|k| *k = keys_with(1, None)).unwrap();
    let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 7));
    let line = |k: &str, dv: &str| serde_json::to_string(&ask(k, dv)).unwrap();
    let a = srv.answer(ip, &line(&key(1), &dev(1)), T0);
    assert!(a.ok && a.permit.is_some() && a.sig.is_some());
    // written to disk, with the computer
    assert_eq!(srv.store.read().unwrap().keys[0].devices.len(), 1);
    let a = srv.answer(ip, &line(&key(1), &dev(2)), T0);
    assert_eq!(a.code.as_deref(), Some(code::DEVICES));
    // guessing: after the allowed wrong tries even a right key waits
    for n in 2..2 + license::WRONG_TRIES as u8 {
        assert_eq!(srv.answer(ip, &line(&key(n), &dev(1)), T0 + 1).code.as_deref(), Some(code::UNKNOWN));
    }
    let a = srv.answer(ip, &line(&key(1), &dev(1)), T0 + 2);
    assert_eq!(a.code.as_deref(), Some(code::BUSY));
    assert!(a.wait_s.unwrap() > 0);
    assert_eq!(srv.answer(ip, "{not json", T0 + license::WRONG_WINDOW + 10).code.as_deref(), Some(code::BAD));
    // the log names neither the key nor the computer in full
    let log = std::fs::read_to_string(d.join("license.log")).unwrap();
    assert!(!log.contains(&key(1)) && !log.contains(&dev(1)));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn signing_key_is_made_once_and_kept() {
    let d = tmp("sign");
    let (a, fresh) = Signer::load_or_make(&d).unwrap();
    assert!(fresh);
    let (b, fresh) = Signer::load_or_make(&d).unwrap();
    assert!(!fresh);
    assert_eq!(a.public_hex(), b.public_hex());
    let _ = std::fs::remove_dir_all(&d);
}
