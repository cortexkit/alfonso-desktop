use super::*;

#[test]
fn step_log_exact_read_keeps_object_arguments_and_output() {
    let body = fixture_bytes!("phone-reader-unreadable-part-v1/02-exact-read.json");
    let wrapped = exact_message(body, "msg_b").unwrap();
    let value: Value = serde_json::from_slice(body).unwrap();
    // Occipital wraps every reply, so a bare one is not a reply at all.
    assert!(exact_message(&serde_json::to_vec(&value["result"]).unwrap(), "msg_b").is_err());
    assert!(
        matches!(&wrapped.message.parts[0], Part::Tool { arguments: Some(args), content: Some(output), .. }
        if serde_json::from_str::<Value>(args).unwrap() == serde_json::json!({"path":"shot.png"})
            && output == "An image of 1200x800.")
    );
    assert!(exact_message(br#"{"result":{"messages":[]}}"#, "msg_b").is_err());
}
