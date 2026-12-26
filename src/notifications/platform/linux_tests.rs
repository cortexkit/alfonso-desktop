//! The app's side of the desktop's notification service, against a stand-in
//! for that service on a connection of its own.

use std::{
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    time::Duration,
};

use zbus::{Guid, connection::Builder, zvariant::OwnedValue};

use super::*;

/// What the service was asked: the texts it showed, numbered from one, and the
/// numbers it closed.
#[derive(Default)]
struct Asked {
    shown: Vec<String>,
    closed: Vec<u32>,
}

struct Service {
    asked: Arc<Mutex<Asked>>,
    markup: bool,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Service {
    fn get_capabilities(&self) -> Vec<String> {
        let markup = self.markup.then(|| "body-markup".to_owned());
        ["actions".to_owned()].into_iter().chain(markup).collect()
    }

    fn close_notification(&self, id: u32) {
        self.asked.lock().unwrap().closed.push(id);
    }

    #[expect(clippy::too_many_arguments, reason = "the service's own call has them")]
    fn notify(
        &self,
        _program: String,
        _replaces: u32,
        _icon: String,
        _title: String,
        text: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _timeout: i32,
    ) -> u32 {
        let mut asked = self.asked.lock().unwrap();
        asked.shown.push(text);
        u32::try_from(asked.shown.len()).unwrap()
    }
}

fn about(key: &str, body: &str) -> Request {
    Request::Post(Post {
        key: key.into(),
        run: "this-run".into(),
        title: "Clio asks".into(),
        body: body.into(),
        picture: None,
    })
}

async fn until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..2_000 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{what} never came");
}

#[test]
fn a_press_brings_the_desktops_permission_and_an_answered_items_notification_goes() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    for markup in [false, true] {
        runtime.block_on(played(markup));
    }
}

async fn played(markup: bool) {
    let asked = Arc::<Mutex<Asked>>::default();
    let (ours, theirs) = UnixStream::pair().unwrap();
    let service = Service {
        asked: asked.clone(),
        markup,
    };
    let (bus, desktop) = tokio::try_join!(
        Builder::async_io_unix_stream(ours).p2p().build(),
        Builder::async_io_unix_stream(theirs)
            .server(Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(PATH, service)
            .unwrap()
            .build(),
    )
    .unwrap();
    let clicks = Mutex::new(Vec::new());
    let clicked = |click: Click| {
        clicks
            .lock()
            .unwrap()
            .push((click.key, click.run, click.token));
    };
    let press = async |id: u32| {
        desktop
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "ActionInvoked",
                &(id, "default"),
            )
            .await
            .unwrap();
    };
    let shown = |count: usize| {
        let asked = &asked;
        move || asked.lock().unwrap().shown.len() == count
    };

    let (send, mut requests) = mpsc::unbounded_channel();
    let first = about("ask", "Is Vec<u8> & &str fine?");
    let script = async {
        until("the first notification", shown(1)).await;
        let text = asked.lock().unwrap().shown[0].clone();
        if markup {
            assert_eq!(text, "Is Vec&lt;u8&gt; &amp; &amp;str fine?");
        } else {
            assert_eq!(text, "Is Vec<u8> & &str fine?");
        }
        desktop
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "ActivationToken",
                &(1u32, "permission"),
            )
            .await
            .unwrap();
        press(1).await;
        until("the press", || !clicks.lock().unwrap().is_empty()).await;

        // Answered in the app: out of the list, and its press means nothing.
        send.send(about("answered", "Ship it?")).ok().unwrap();
        until("the second notification", shown(2)).await;
        send.send(Request::Remove("answered".into())).ok().unwrap();
        until("its end", || asked.lock().unwrap().closed == [2]).await;
        press(2).await;

        // Another word about the same item leaves only the newer one.
        send.send(about("twice", "Which one?")).ok().unwrap();
        send.send(about("twice", "Which one, then?")).ok().unwrap();
        until("the fourth notification", shown(4)).await;
        assert_eq!(asked.lock().unwrap().closed, [2, 3]);
        press(4).await;
        until("its press", || clicks.lock().unwrap().len() > 1).await;
    };
    tokio::select! {
        ended = serve(&bus, first, &mut requests, &clicked) => panic!("ended early: {ended:?}"),
        () = script => {}
    }
    let run = || "this-run".to_owned();
    assert_eq!(
        *clicks.lock().unwrap(),
        [
            ("ask".to_owned(), run(), Some("permission".to_owned())),
            ("twice".to_owned(), run(), None),
        ]
    );
}
