use std::net::{IpAddr, Ipv4Addr};

use rh_server::accounts::Accounts;
use rh_server::collab::proto::{AdminAct, Login, Role};
use rh_server::collab::server::Gate;

fn login(user: &str, password: &str, invite: Option<&str>) -> Login {
    Login { user: user.into(), password: password.into(), invite: invite.map(Into::into) }
}

fn fresh(name: &str) -> (std::path::PathBuf, Accounts) {
    let dir = std::env::temp_dir().join(format!("rh-acc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = Accounts::open(&dir.join("users.json")).unwrap();
    (dir, a)
}

const IP: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));

#[test]
fn invitations_passwords_and_roles_survive_a_restart() {
    let (dir, a) = fresh("roles");
    let code = a.invite(Role::Owner, None, "test").unwrap();
    let w = a.login(IP, &login("Хозяйка", "secret-1", Some(&code.to_lowercase()))).unwrap();
    assert_eq!((w.user.as_str(), w.role), ("Хозяйка", Role::Owner));
    assert!(a.login(IP, &login("Другой", "secret-2", Some(&code))).is_err(), "an invitation works once");
    let (_, ed) = a.admin("Хозяйка", &AdminAct::Invite { role: Role::Editor }).unwrap();
    a.login(IP, &login("Петя", "petya-pw", ed.as_deref())).unwrap();
    drop(a);

    let a = Accounts::open(&dir.join("users.json")).unwrap();
    let text = std::fs::read_to_string(dir.join("users.json")).unwrap();
    assert!(!text.contains("petya-pw") && !text.contains(&code), "no password or code is kept as typed");
    assert_eq!(a.login(IP, &login("ПЕТЯ", "petya-pw", None)).unwrap().role, Role::Editor, "names match in any case");
    assert_eq!(a.login(IP, &login("Петя", "wrong-pw", None)).unwrap_err().0, "login");
    assert!(a.admin("Хозяйка", &AdminAct::SetRole { user: "Хозяйка".into(), role: Role::Viewer }).is_err(), "the last owner stays");
    a.admin("Хозяйка", &AdminAct::Block { user: "петя".into() }).unwrap();
    assert_eq!(a.login(IP, &login("Петя", "petya-pw", None)).unwrap_err().0, "blocked");
    assert!(a.admin("Хозяйка", &AdminAct::Block { user: "Хозяйка".into() }).is_err(), "no one locks himself out");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_passwords_from_one_address_make_it_wait() {
    let (dir, a) = fresh("limits");
    let code = a.invite(Role::Editor, None, "test").unwrap();
    a.login(IP, &login("Зина", "zina-pw-1", Some(&code))).unwrap();
    for k in 0..5 {
        assert_eq!(a.login(IP, &login("Зина", &format!("wrong {k}"), None)).unwrap_err().0, "login");
    }
    assert_eq!(a.login(IP, &login("Зина", "zina-pw-1", None)).unwrap_err().0, "wait", "even the right password waits");
    let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
    assert!(a.login(other, &login("Зина", "zina-pw-1", None)).is_ok(), "another address is not held up");
    let _ = std::fs::remove_dir_all(&dir);
}
