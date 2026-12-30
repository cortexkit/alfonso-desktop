use super::*;
use subc_client_rs::PermissionStatusState as State;

macro_rules! body {
    ($name:literal, $side:literal) => {
        include_bytes!(concat!(
            "../../../../../../fixtures/permission-request-v1-pretag/",
            $name,
            "-",
            $side,
            ".json"
        ))
    };
}

#[test]
fn permission_request_recordings() {
    use Pair::*;
    macro_rules! recorded {
        ($name:literal, $pair:ident, $state:ident $(, $restart:literal)?) => {{
            let pair = $pair;
            assert_eq!(pair.request().2.as_slice(), body!($name, "request"));
            let RequestAnswer::State(row) = read(pair, body!($name, "response")) else {
                panic!("{} did not decode", $name);
            };
            assert_eq!(row.state, State::$state);
            let restart = [$( $restart, )?].first().copied();
            assert_eq!(row.relaunch_required, restart);
        }};
    }
    recorded!("screen", Screen, NotRequested);
    recorded!("screen-granted", Screen, Granted, false);
    recorded!("screen-restart", Screen, Granted, true);
    recorded!("screen-unknown", Screen, Unknown);
    recorded!("calendar", Calendar, NotRequested);
    recorded!("calendar-denied", Calendar, Denied);
    recorded!("reminders", Reminders, NotRequested);
    recorded!("contacts", Contacts, NotRequested);
    recorded!("contacts-unavailable", Contacts, Unavailable);

    assert_eq!(Screen.request().2.as_slice(), body!("unstamped", "request"));
    assert_eq!(
        read(Screen, body!("unstamped", "response")),
        RequestAnswer::Refused("operator_authority_required".into())
    );
    let invalid = Params {
        feature: F::ComputerUse,
        permission: P::Accessibility,
    };
    assert_eq!(
        request(Op::PermissionRequest, &invalid).2.as_slice(),
        body!("invalid", "request")
    );
    assert_eq!(
        read(Screen, body!("invalid", "response")),
        RequestAnswer::Refused("invalid_request".into())
    );
}

#[test]
fn permission_request_checks_the_pair_and_distinguishes_an_old_module() {
    assert_eq!(
        read(Pair::Calendar, body!("screen", "response")),
        RequestAnswer::Failed
    );
    assert_eq!(
        read(Pair::Screen, br#"{"outcome":"unknown_method"}"#),
        RequestAnswer::Unsupported
    );
    assert_eq!(
        read(Pair::Screen, br#"{"result":{"rows":[]}}"#),
        RequestAnswer::Failed
    );
}
