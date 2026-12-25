#[path = "setting_publish/admission.rs"]
mod admission;
#[path = "setting_publish/answers.rs"]
mod answers;
#[path = "setting_publish/coverage.rs"]
mod coverage;
#[path = "setting_publish/evidence.rs"]
mod evidence;
#[path = "setting_publish/observe.rs"]
mod observe;
#[path = "setting_publish/plan.rs"]
mod plan;
#[path = "setting_publish/press.rs"]
mod press;
#[path = "setting_publish/replies.rs"]
mod replies;
mod retry {
    include!("setting_publish/retry.rs");

    mod interleavings {
        include!("setting_publish/interleavings.rs");
    }
}
#[path = "setting_publish/review.rs"]
mod review;
#[path = "setting_publish/status.rs"]
mod status;
