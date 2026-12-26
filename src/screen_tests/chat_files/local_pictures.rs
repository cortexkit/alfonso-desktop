use super::*;
use crate::chat::served;
use crate::screen_tests::arrivals::{Pictures, crop};
use alfonso_core::wire::{
    Op,
    transcript::{Message, Part, Role},
    upload::sha256,
};
use serde_json::json;

const WORDS: &str = "The first map follows the northern ridge and the second follows the observatory trail. Compare both with the small survey marker before we choose the next route in the morning.";

fn stage_maps(rt: &mut Runtime<App>, agent: &str, count: usize, side: u32) {
    let agent = agent.to_owned();
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        s.computer_calls = Some(Default::default());
        for index in 0..count {
            let bytes = crate::chat::scenes::map_png(side, side, index);
            let file = attachments::stage("Survey map.png", bytes).unwrap();
            crate::chat::files::scene_picture(s, &file);
            s.composer_mut(&agent).unwrap().files.staged.push(file);
        }
        s.chat_draft(crate::state::FIRST, &agent).insert(WORDS);
    });
    while_ready(rt, |r| {
        rect_of(r, &format!("open-staged-{}", count - 1)).is_some()
    });
}

fn while_ready(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let start = Instant::now();
    while !ready(rt) && start.elapsed().as_secs() < 4 {
        rt.frame(0.);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        ready(rt),
        "the expected chat state did not reach the window"
    );
}

fn inside(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    let [x, y, w, h] = at(rt, key);
    [x + 8., y + 8., w - 16., h - 16.]
}

fn picture_pixels(rt: &mut Runtime<App>, gpu: &mut Pictures, count: usize) -> Vec<Vec<u8>> {
    let image = gpu.capture(rt);
    (0..count)
        .map(|index| {
            let [x, y, w, h] = at(rt, &format!("message-file-{index}"));
            crop(&image, [x + w / 2. - 20., y + h / 2. - 20., 40., 40.])
        })
        .collect()
}

fn picture_visible(rgba: &[u8]) -> bool {
    let mut pixels = rgba.as_chunks::<4>().0.iter();
    pixels
        .next()
        .is_some_and(|first| pixels.any(|other| other != first))
}

fn picture_signature(rgba: &[u8]) -> [u32; 3] {
    let pixels = rgba.as_chunks::<4>().0;
    assert!(!pixels.is_empty());
    [0, 1, 2].map(|channel| {
        pixels
            .iter()
            .map(|pixel| u32::from(pixel[channel]))
            .sum::<u32>()
            / pixels.len() as u32
    })
}

fn assert_same_pictures(actual: &[Vec<u8>], expected: &[Vec<u8>], why: &str) {
    assert_eq!(actual.len(), expected.len());
    for (i, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        let a = picture_signature(actual);
        let b = picture_signature(expected);
        assert!(
            picture_visible(actual) && a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3),
            "{why}: picture {i} changed from {b:?} to {a:?}"
        );
    }
}

fn transcript_message(id: &str, client: Option<String>, parts: Vec<Part>, ordinal: u64) -> Message {
    Message {
        message_id: id.to_owned(),
        ordinal: Some(ordinal),
        role: Role::User,
        reply_method: Default::default(),
        parts,
        host_frames: Vec::new(),
        orders: Vec::new(),
        rich_ui: None,
        created_at_ms: None,
        client_message_id: client,
        marks: Default::default(),
        error: None,
        model_fallback: None,
        runner_entry: None,
    }
}

fn file_part(name: &str, digest: Option<String>) -> Part {
    Part::File {
        name: Some(name.to_owned()),
        mime: Some("image/png".into()),
        bytes: None,
        sha256: digest,
        width: None,
        height: None,
        video: None,
    }
}

fn pending(rt: &Runtime<App>) -> (String, Vec<String>) {
    let sent = rt.state.data.outbox.sent.last().expect("the gated send");
    (
        sent.id.clone(),
        sent.files.iter().map(|file| sha256(&file.bytes)).collect(),
    )
}

fn record(rt: &mut Runtime<App>, agent: &str, message: Message) {
    let agent = agent.to_owned();
    rt.update(move |s, _| {
        let key = s.data.chat_of(&agent).unwrap();
        s.data.chat_stores(&key, &[message]);
        s.chat_sends.as_mut().unwrap().clear();
        s.draw_chat_lists();
    });
    rt.frame(0.);
}

fn land(rt: &mut Runtime<App>, agent: &str, id: String, files: Vec<Part>, ordinal: u64) {
    let mut parts = vec![Part::Text(WORDS.into())];
    parts.extend(files);
    record(
        rt,
        agent,
        transcript_message(&format!("stored-{ordinal}"), Some(id), parts, ordinal),
    );
}

fn thumb_reads(rt: &Runtime<App>) -> Vec<String> {
    crate::panes::device_approvals::calls::requests(rt)
        .into_iter()
        .filter(|(op, _)| *op == Op::OccipitalMedia)
        .map(|(_, body)| body.to_string())
        .collect()
}

#[test]
fn the_first_frame_of_a_send_draws_pictures_whose_tiles_were_drawn() {
    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 3, 140);
    let mut gpu = Pictures::new();
    let tray = gpu.capture(&mut rt);
    for index in 0..3 {
        assert!(picture_visible(&crop(
            &tray,
            inside(&rt, &format!("open-staged-{index}"))
        )));
    }
    send(&mut rt);
    for pixels in picture_pixels(&mut rt, &mut gpu, 3) {
        assert!(
            picture_visible(&pixels),
            "the send's first frame left a drawn tile empty"
        );
    }
    let (id, _) = pending(&rt);
    let status = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(&format!("sent-state-{id}")))
        .expect("last row's status");
    assert_eq!(
        status.visible, status.rect,
        "the footer was clipped in the last row"
    );
}

#[test]
fn the_first_stored_frame_keeps_three_local_pictures_and_sends_no_thumbnail_read() {
    use crate::shown::Shown;

    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 3, 140);
    send(&mut rt);
    let mut gpu = Pictures::new();
    let before = picture_pixels(&mut rt, &mut gpu, 3);
    let (id, digests) = pending(&rt);
    let original = Arc::downgrade(&rt.state.data.outbox.sent[0].files[0].bytes);
    let before_settlement = Shown::version(&rt.state.chat_files);
    land(
        &mut rt,
        &agent,
        id,
        digests
            .into_iter()
            .map(|digest| file_part("Survey map.png", Some(digest)))
            .collect(),
        1,
    );
    let settled = Shown::version(&rt.state.chat_files);
    assert_ne!(
        settled, before_settlement,
        "settling pictures did not write chat_files"
    );
    let s = &mut rt.state;
    s.data.settle_listed(&mut s.chat_files);
    assert_eq!(
        Shown::version(&s.chat_files),
        settled,
        "no send was left to settle"
    );
    rt.frame(0.);
    assert_eq!(
        thumb_reads(&rt).len(),
        0,
        "the stored message read thumbnails it already held"
    );
    assert!(rt.state.chat_files.wants().is_empty());
    assert_same_pictures(
        &picture_pixels(&mut rt, &mut gpu, 3),
        &before,
        "the stored message changed the pictures",
    );
    // The person looks at what they just sent: it opens from this app's own
    // copy, although the outbox let go of it.
    assert!(rt.state.data.outbox.sent.is_empty());
    assert!(original.upgrade().is_some(), "the sent picture is kept");
    let open = labelled(&rt, "Open Survey map.png").expect("a stored picture opens");
    click(&mut rt, open);
    while_ready(&mut rt, |r| rect_of(r, "reader-image").is_some());
    assert_eq!(thumb_reads(&rt).len(), 0, "it was read back from the chat");
}

/// While a message waits, the chat's list names its picture and has nothing to
/// draw it from. The person sent it from here, so it stays the picture they saw.
#[test]
fn a_sent_picture_never_becomes_its_name_while_the_message_waits() {
    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 1, 140);
    send(&mut rt);
    let mut gpu = Pictures::new();
    let before = picture_pixels(&mut rt, &mut gpu, 1);
    let (id, digests) = pending(&rt);

    let (waits, of) = (id.clone(), agent.clone());
    rt.update(move |s, _| {
        let key = s.data.chat_of(&of).unwrap();
        let send = json!({"clientMessageId": waits, "state": "queued"});
        let send = serde_json::from_value(send).unwrap();
        let parts = json!([
            {"type": "text", "text": WORDS},
            {"type": "file", "name": "Survey map.png", "mime": "image/png"},
        ]);
        s.data.chat_waits_with(&key, &[send], &parts);
        s.chat_sends.as_mut().unwrap().clear();
        s.draw_chat_lists();
    });
    rt.frame(0.);
    let chat = rt.state.data.chat_of(&agent).unwrap();
    let held = rt.state.data.held_chat_list(&chat).unwrap().held();
    assert!(held.entry(&id).is_some(), "the list has the message");
    let why = "the picture went while its message waited";
    assert_same_pictures(&picture_pixels(&mut rt, &mut gpu, 1), &before, why);

    let part = file_part("Survey map.png", Some(digests[0].clone()));
    land(&mut rt, &agent, id, vec![part], 1);
    let why = "the picture went when its message was stored";
    assert_same_pictures(&picture_pixels(&mut rt, &mut gpu, 1), &before, why);
}

#[test]
fn a_stored_message_from_elsewhere_still_reads_each_thumbnail() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        s.computer_calls = Some(Default::default());
    });
    let digs: Vec<_> = (0..3).map(|at| format!("{at:064x}")).collect();
    let parts = digs
        .iter()
        .map(|digest| file_part("Remote map.png", Some(digest.clone())))
        .collect();
    record(&mut rt, &agent, transcript_message("phone", None, parts, 1));
    while_ready(&mut rt, |r| thumb_reads(r).len() == 3);
    assert!(
        digs.iter()
            .all(|digest| thumb_reads(&rt).iter().any(|read| read.contains(digest)))
    );
}

#[test]
fn an_evicted_local_picture_is_read_again_when_in_sight() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_files.charge_for_test(12_000));
    stage_maps(&mut rt, &agent, 2, 32);
    send(&mut rt);
    let (id, digests) = pending(&rt);
    land(
        &mut rt,
        &agent,
        id,
        digests
            .iter()
            .map(|digest| file_part("Survey map.png", Some(digest.clone())))
            .collect(),
        1,
    );
    while_ready(&mut rt, |r| !thumb_reads(r).is_empty());
    let reads = thumb_reads(&rt);
    assert_eq!(
        reads.len(),
        1,
        "only the oldest display copy should have been evicted"
    );
    assert!(
        reads[0].contains(&digests[0]),
        "the older display copy should be evicted first"
    );
}

#[test]
fn two_pictures_with_the_same_name_and_different_bytes_keep_their_own_pictures() {
    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 2, 140);
    send(&mut rt);
    let mut gpu = Pictures::new();
    let mut before = picture_pixels(&mut rt, &mut gpu, 2);
    assert_ne!(
        picture_signature(&before[0]),
        picture_signature(&before[1]),
        "the same-name maps must have distinct pictures"
    );
    let (id, digests) = pending(&rt);
    let mut files: Vec<_> = digests
        .into_iter()
        .map(|digest| file_part("Survey map.png", Some(digest)))
        .collect();
    files.reverse();
    before.reverse();
    land(&mut rt, &agent, id, files, 1);
    assert_same_pictures(
        &picture_pixels(&mut rt, &mut gpu, 2),
        &before,
        "the stored files did not follow their digests",
    );
}

#[test]
fn a_stored_file_without_a_digest_falls_back_to_the_sends_order() {
    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 2, 140);
    send(&mut rt);
    let mut gpu = Pictures::new();
    let before = picture_pixels(&mut rt, &mut gpu, 2);
    let (id, _) = pending(&rt);
    land(
        &mut rt,
        &agent,
        id,
        vec![
            file_part("Renamed by host.png", None),
            file_part("Another.png", None),
        ],
        1,
    );
    assert_same_pictures(
        &picture_pixels(&mut rt, &mut gpu, 2),
        &before,
        "the digestless files did not keep their positions",
    );
    assert!(thumb_reads(&rt).is_empty());
}

fn bubble(rt: &Runtime<App>, id: &str) -> [f32; 4] {
    let suffix = format!("/user-{}/message-bubble", served::person(id));
    let elements = rt.elements();
    elements
        .iter()
        .find(|e| e.path.ends_with(&suffix))
        .map_or_else(
            || {
                let parent = elements
                    .iter()
                    .position(|e| e.key.as_deref() == Some(&format!("user-{}", served::person(id))))
                    .unwrap();
                elements
                    .iter()
                    .find(|e| {
                        e.parent == Some(parent) && e.key.as_deref() == Some("message-bubble")
                    })
                    .expect("the message's bubble")
                    .rect
            },
            |e| e.rect,
        )
}

fn wrapped_words(rt: &Runtime<App>, words: &str) -> Vec<String> {
    let element = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words))
        .expect("the message's words");
    let [x, y, _, _] = element.rect;
    let height = element.text_size.expect("laid-out words")[1];
    let line_height = 18.;
    let count = (height / line_height).round() as usize;
    let mut starts = (0..count)
        .map(|line| {
            rt.text_offset_at(&element.path, x, y + line_height * (line as f32 + 0.5))
                .expect("a byte offset at the start of each drawn line")
        })
        .collect::<Vec<_>>();
    starts.push(words.len());
    starts
        .windows(2)
        .map(|range| words[range[0]..range[1]].to_owned())
        .collect()
}

/// In a chat that shows one sent message: the right edge of the widest drawn
/// line of its first words, and the right edge of its bubble.
fn words_and_bubble_edges(rt: &Runtime<App>) -> (f32, f32) {
    let elements = rt.elements();
    let keyed = |key: &str| {
        let mut found = elements.iter().filter(|e| e.key.as_deref() == Some(key));
        let element = found
            .next()
            .unwrap_or_else(|| panic!("no element keyed {key}"));
        assert!(found.next().is_none(), "more than one element keyed {key}");
        element
    };
    let [left, _, width, _] = keyed("message-bubble").rect;
    let words = keyed("message-words-0");
    let drawn = words.text_size.expect("laid-out words")[0];
    (words.rect[0] + drawn, left + width)
}

/// A pasted path has no space to break at and is wider than the bubble. The
/// person saw one run out of its bubble and under the panes beside the chat.
#[test]
fn a_word_wider_than_the_bubble_breaks_inside_it() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    let path = format!(
        "/Users/ada/.local/share/cortexkit/worktrees/{}/sheet.png",
        "195cefbcd6a91fff9597174c81417c4e".repeat(8)
    );
    record(
        &mut rt,
        &agent,
        transcript_message(
            "long",
            None,
            vec![Part::Text(format!("{path}\n\nA friend sent me this."))],
            1,
        ),
    );
    let (words, bubble) = words_and_bubble_edges(&rt);
    assert!(
        words <= bubble + 0.5,
        "the words end at {words}, past the bubble's edge at {bubble}"
    );
}

/// A path wider than the chat's column, in a reply's running text and in a
/// list item of it: the words end inside the reply's own column.
#[test]
fn a_word_wider_than_the_column_breaks_inside_an_alfonsos_reply() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    let path = format!(
        "/Users/ada/.local/share/cortexkit/worktrees/{}/sheet.png",
        "195cefbcd6a91fff9597174c81417c4e".repeat(8)
    );
    let mut reply = transcript_message(
        "reply",
        None,
        vec![Part::Text(format!(
            "The sheet is at {path} and nowhere else.\n\n- One more: {path}\n"
        ))],
        1,
    );
    reply.role = Role::Assistant;
    reply.reply_method = alfonso_core::wire::transcript::ReplyMethod::Text;
    record(&mut rt, &agent, reply);
    all_words_out(&mut rt);
    let elements = rt.elements();
    let said = elements
        .iter()
        .find(|e| e.key.as_deref().is_some_and(|key| key.starts_with("said-")))
        .expect("the reply");
    let edge = said.rect[0] + said.rect[2];
    let inside = format!("{}/", said.path);
    let mut measured = 0;
    for words in elements
        .iter()
        .filter(|e| e.path.starts_with(&inside) && e.text.is_some())
    {
        let Some(size) = words.text_size else {
            continue;
        };
        measured += 1;
        assert!(
            words.rect[0] + size[0] <= edge + 0.5,
            "{:?} ends at {}, past the reply's edge at {edge}",
            words
                .text
                .as_deref()
                .map(|text| &text[..text.len().min(40)]),
            words.rect[0] + size[0]
        );
    }
    assert!(
        measured >= 2,
        "the reply's paragraph and list were not measured"
    );
}

#[test]
fn a_send_handoff_keeps_the_visible_rows_the_bubble_and_each_wrapped_line() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    record(
        &mut rt,
        &agent,
        transcript_message(
            "older",
            None,
            vec![Part::Text("A previous note about the survey.".into())],
            1,
        ),
    );
    stage_maps(&mut rt, &agent, 1, 140);
    send(&mut rt);
    let (id, digests) = pending(&rt);
    let pane = rt.state.view_of(crate::state::FIRST).root.panes()[0].0;
    let visible = |rt: &Runtime<App>| {
        let chat = rt
            .state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap();
        let keys = chat.row_keys();
        keys[chat.in_sight()]
            .iter()
            .map(|key| (key.clone(), at(rt, key)))
            .collect::<Vec<_>>()
    };
    let before = visible(&rt);
    let built = rt
        .state
        .chat_reader(crate::state::FIRST, pane, &agent)
        .unwrap()
        .built_rows();
    let box_before = bubble(&rt, &id);
    let lines_before = wrapped_words(&rt, WORDS);
    assert!(
        lines_before.len() > 1,
        "the long message must wrap: {lines_before:?}"
    );
    assert_eq!(lines_before.concat(), WORDS);
    land(
        &mut rt,
        &agent,
        id.clone(),
        vec![file_part("Survey map.png", Some(digests[0].clone()))],
        2,
    );
    let after = visible(&rt);
    assert!(before.len() >= 2);
    assert_eq!(
        before.iter().map(|(key, _)| key).collect::<Vec<_>>(),
        after.iter().map(|(key, _)| key).collect::<Vec<_>>()
    );
    for ((key, a), (_, b)) in before.iter().zip(after) {
        assert!(
            a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1.),
            "row {key} moved: {a:?} to {b:?}"
        );
    }
    assert_eq!(box_before, bubble(&rt, &id));
    assert_eq!(lines_before, wrapped_words(&rt, WORDS));
    let built = rt
        .state
        .chat_reader(crate::state::FIRST, pane, &agent)
        .unwrap()
        .built_rows()
        - built;
    println!(
        "send handoff: {built} row builds, {} rows in sight",
        before.len()
    );
}

#[test]
fn a_status_only_footer_leaves_two_points_before_the_next_message_and_never_moves_it() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    record(
        &mut rt,
        &agent,
        transcript_message(
            "older",
            None,
            vec![Part::Text("The real chat starts here.".into())],
            1,
        ),
    );
    stage_maps(&mut rt, &agent, 1, 140);
    send(&mut rt);
    let (id, digests) = pending(&rt);
    reply(&mut rt, SendState::Taken, vec![Upload::NotDone]);
    let owner = agent.clone();
    rt.update(move |s, _| {
        s.chat_draft(crate::state::FIRST, &owner)
            .insert("Also bring the spare batteries.")
    });
    while_ready(&mut rt, |r| rect_of(r, "send").is_some());
    focus(&mut rt, &agent);
    physical_return(&mut rt);
    let (next, _) = pending(&rt);
    assert_ne!(next, id, "both messages are on their way");
    let status = at(&rt, &format!("sent-state-{id}"));
    let following = bubble(&rt, &next);
    let gap = following[1] - status[1] - status[3];
    assert!(gap >= 2., "status height {} and gap {gap}", status[3]);
    land(
        &mut rt,
        &agent,
        id,
        vec![file_part("Survey map.png", Some(digests[0].clone()))],
        2,
    );
    assert_eq!(
        bubble(&rt, &next),
        following,
        "the next bubble moved when the status went away"
    );
}

#[test]
fn a_stored_picture_opens_from_an_original_the_tray_still_holds() {
    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 1, 140);
    let digest = sha256(&rt.state.composer(&agent).unwrap().files.staged[0].bytes);
    record(
        &mut rt,
        &agent,
        transcript_message(
            "elsewhere",
            None,
            vec![file_part("Original map.png", Some(digest))],
            1,
        ),
    );
    let open = labelled(&rt, "Open Original map.png").expect("the picture opens the stored file");
    click(&mut rt, open);
    while_ready(&mut rt, |r| rect_of(r, "reader-image").is_some());
    assert!(thumb_reads(&rt).is_empty());
}

#[test]
fn a_digestless_file_does_not_guess_between_two_equal_sends_without_client_ids() {
    let (mut rt, agent) = chat();
    stage_maps(&mut rt, &agent, 1, 140);
    send(&mut rt);
    reply(&mut rt, SendState::Taken, vec![Upload::NotDone]);
    stage_maps(&mut rt, &agent, 1, 141);
    focus(&mut rt, &agent);
    physical_return(&mut rt);
    assert_eq!(rt.state.data.outbox.sent.len(), 2);
    record(
        &mut rt,
        &agent,
        transcript_message(
            "without-client-id",
            None,
            vec![Part::Text(WORDS.into()), file_part("Map.png", None)],
            1,
        ),
    );
    // Only the name a message was sent with tells which it is, so both sends stay.
    assert_eq!(rt.state.data.outbox.sent.len(), 2);
    assert_eq!(
        at(&rt, "message-file-0")[3],
        28.,
        "unknown send must show a file chip, not either send's picture"
    );
    assert!(thumb_reads(&rt).is_empty());
}
