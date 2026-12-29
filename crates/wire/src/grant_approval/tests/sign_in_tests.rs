//! "Until you revoke it" for a saved login, where the yes also covers signing
//! in: the one signature is over the recorded permission
//! (`fixtures/secret-sign-in-v1`).

use super::signing_tests::{TestSigner, der};
use super::*;
use crate::saved_login_sign_in::tests::{FILED, GRANT, assert_recorded, permission, served};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};

#[test]
fn the_lasting_permission_gives_the_recorded_answer_on_every_route() {
    let suite = permission();
    for (route, key) in [
        ("local-desktop", 8),
        ("paired-desktop", 7),
        ("paired-phone", 7),
    ] {
        let mut fixture = Fixture::new(0, false);
        let record = served(&suite, route);
        fixture.id = record["elicitationId"].as_str().unwrap().into();
        fixture.list_record(record);
        let signer = SigningKey::from_slice(&[key; 32]).unwrap();
        let public = signer.verifying_key().to_encoded_point(false);
        let public = ApprovalPublicKey::P256(public.as_bytes().try_into().unwrap());
        fixture.register_key(ApprovalKey::from_public(public).unwrap());

        let current = fixture.at(FILED, &Utc);
        let mut rules = Rules::default();
        let opening = rules
            .open_picked(&current, OWNER, &fixture.id, Some(GRANT))
            .unwrap();
        let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
        let (mut gate, now) = pressed(OWNER, &intent);
        let Started::Sign(job) = rules.start(&current, &mut gate, now, intent).unwrap() else {
            panic!("a permission is signed");
        };
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            let signature: Signature = signer.sign(input.text());
            Ok(der(signature))
        }));
        let request = rules.signing_finished(&current, result).unwrap();
        let recorded = &suite[route]["answers"]["until-you-revoke-it"]["answer"];
        assert_recorded(recorded, request.params());
    }
}
