//! The words and parts of each sample Getting started page, in the pages'
//! order. Every page is plain sample data: nothing here reads a module or
//! writes anything. The sample names are the computer "Studio", the person
//! "Alex Rivera" and the assistant "Alba".

/// What stands at a list row's start.
#[derive(Clone, Copy)]
pub(super) enum Glyph {
    /// A Lucide icon, by its name.
    Icon(&'static str),
    /// A model provider's mark, by the provider's id.
    Provider(&'static str),
}

/// What stands at a list row's end.
#[derive(Clone, Copy)]
pub(super) enum End {
    Nothing,
    /// A command, such as "Sign in…".
    Button(&'static str),
    /// A finished state, such as "Signed in", with a tick.
    Done(&'static str),
}

#[derive(Clone, Copy)]
pub(super) struct Field {
    pub label: &'static str,
    pub value: &'static str,
    /// Picked from a list rather than typed.
    pub select: bool,
    /// The value is the field's placeholder: nothing is typed yet.
    pub empty: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Opt {
    pub name: &'static str,
    pub body: &'static str,
    pub on: bool,
    /// One of several that can be ticked together, rather than one answer.
    pub check: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub glyph: Glyph,
    pub name: &'static str,
    pub body: &'static str,
    pub end: End,
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    /// A caption over the parts that follow.
    Cap(&'static str),
    /// A quiet sentence.
    Note(&'static str),
    Tip(&'static str),
    Warning(&'static str),
    Field(Field),
    /// Two parts side by side.
    Pair(&'static [Part; 2]),
    Opt(Opt),
    Row(Row),
    /// Creatures to choose from, the first one chosen, by sample Alfonso id.
    Pick(&'static [&'static str]),
    /// A progress bar, done to this share.
    Track(f32),
    /// More room before the next part.
    Space,
}

pub(super) struct Page {
    pub key: &'static str,
    /// The step's name, which the head shows.
    pub label: &'static str,
    pub title: &'static str,
    pub lead: &'static str,
    pub parts: &'static [Part],
    pub action: &'static str,
    pub skip: Option<&'static str>,
    pub back: bool,
    /// The sample Alfonso whose creature stands over the title.
    pub creature: Option<&'static str>,
}

const fn cap(words: &'static str) -> Part {
    Part::Cap(words)
}

const fn note(words: &'static str) -> Part {
    Part::Note(words)
}

const fn field(label: &'static str, value: &'static str) -> Part {
    Part::Field(Field {
        label,
        value,
        select: false,
        empty: false,
    })
}

const fn select(label: &'static str, value: &'static str) -> Part {
    Part::Field(Field {
        label,
        value,
        select: true,
        empty: false,
    })
}

const fn opt(name: &'static str, body: &'static str, on: bool) -> Part {
    Part::Opt(Opt {
        name,
        body,
        on,
        check: false,
    })
}

const fn row(icon: &'static str, name: &'static str, body: &'static str, end: End) -> Part {
    Part::Row(Row {
        glyph: Glyph::Icon(icon),
        name,
        body,
        end,
    })
}

const fn provider(id: &'static str, name: &'static str, body: &'static str, end: End) -> Part {
    Part::Row(Row {
        glyph: Glyph::Provider(id),
        name,
        body,
        end,
    })
}

const fn button(words: &'static str) -> End {
    End::Button(words)
}

const NO_END: End = End::Nothing;

/// Where a new project's folder goes on Studio.
const fn place(location: &'static str) -> Part {
    row("folder", "New folder on Studio", location, NO_END)
}

const ADD_NOTE: Part = Part::Tip(
    "Add creates the folder, registers the project and approves that folder for its Alfonsos.",
);

const fn page(
    key: &'static str,
    label: &'static str,
    title: &'static str,
    lead: &'static str,
    parts: &'static [Part],
) -> Page {
    Page {
        key,
        label,
        title,
        lead,
        parts,
        action: "Continue",
        skip: None,
        back: true,
        creature: None,
    }
}

impl Page {
    const fn action(mut self, words: &'static str) -> Self {
        self.action = words;
        self
    }

    const fn skip(mut self, words: &'static str) -> Self {
        self.skip = Some(words);
        self
    }

    const fn first(mut self) -> Self {
        self.back = false;
        self
    }

    const fn creature(mut self, id: &'static str) -> Self {
        self.creature = Some(id);
        self
    }
}

/// The welcome, before any step: the app's name, what it is, and Let's go.
pub(super) const WELCOME: &str = "welcome";
pub(super) const WELCOME_TITLE: &str = "Alfonso";
pub(super) const WELCOME_BY: &str = "by CortexKit";
pub(super) const WELCOME_LINE: &str = "Alfonso is where you talk to your AI assistants. CortexKit runs them on your computer, even when this window is closed.";
pub(super) const WELCOME_GO: &str = "Let’s go";

/// The install under way: the parts down the side, and what one of them does.
pub(super) const INSTALLING: &str = "installing";
pub(super) const INSTALLING_LABEL: &str = "Installing";
pub(super) const INSTALLING_PART: &str = "Context and Memory Manager";
pub(super) const INSTALLING_TITLE: &str = "Picking up where you left off.";
pub(super) const INSTALLING_LEAD: &str = "An Alfonso can remember a decision you made weeks ago. You can read its memories, correct them or remove them.";
pub(super) const INSTALLING_EXPLORE: &str = "Explore the parts";
/// The parts installed so far, of the plan's [`PARTS`].
pub(super) const INSTALLED: usize = 10;

/// The parts of a clean install's plan and their download sizes, as
/// `ck setup` listed them on a clean computer
/// (`fixtures/ck-setup-stream-live-v1/clean-mac-21-parts.jsonl`).
pub(super) const PARTS: &[(&str, u64)] = &[
    ("Daemon", 91_994_639),
    ("Agent Foundational Toolkit", 53_589_271),
    ("Context and Memory Manager", 31_026_982),
    ("Usage Limits", 6_962_553),
    ("Credential Vault", 20_686_618),
    ("Local AI Engine", 17_269_807),
    ("Model Catalog", 12_495_303),
    ("Approvals", 7_897_446),
    ("Fonsos and Projects", 20_554_352),
    ("Spending Tracker", 11_281_207),
    ("AI Model Routing", 14_569_077),
    ("Model Runner", 46_529_769),
    ("Browser and Computer Use", 20_376_120),
    ("Service Connections", 24_331_074),
    ("Automations", 14_614_398),
    ("Connected Devices", 21_658_480),
    ("Third-Party Harnesses", 39_581_778),
    ("Agent Coordination", 75_360_718),
    ("Chat Views", 11_730_219),
    ("Voice and Media", 12_236_258),
    ("Backup and Restore", 14_721_621),
];

/// The pages' keys in their order, the welcome and the install among them.
#[cfg(test)]
pub(super) const ORDER: &[&str] = &[
    WELCOME,
    "plan",
    INSTALLING,
    "about",
    "account",
    "join",
    "models",
    "skip-model",
    "import",
    "google",
    "money",
    "local",
    "progress",
    "safety",
    "phone",
    "backup",
    "recovery",
    "connections",
    "first",
    "profile",
    "hello",
    "waiting",
    "return",
    "project",
    "parent",
    "empty",
    "github",
    "public",
    "clone",
    "exists",
];

const CHOICES: [Part; 2] = [
    opt(
        "Personal assistant",
        "Help with everyday work in a personal project. No folder needed.",
        true,
    ),
    opt(
        "Project Alfonso",
        "Work on code in a folder you choose.",
        false,
    ),
];

/// The page with `key`; the welcome and the install are drawn on their own.
pub(super) fn page_of(key: &str) -> Option<&'static Page> {
    PAGES.iter().find(|page| page.key == key)
}

pub(super) static PAGES: &[Page] = &[
    page(
        "plan",
        "Install",
        "What runs on this computer?",
        "CortexKit has separate programs for jobs like storing passwords and running your assistants. Each can update or restart on its own.",
        &[
            cap("CortexKit"),
            row("download", "21 parts", "569 MB to download", button("See all")),
            row(
                "key-round",
                "Credential Vault",
                "Keeps your sign-ins separate from your chats.",
                NO_END,
            ),
            row(
                "shield-check",
                "Approvals",
                "Asks before an assistant gets new access.",
                NO_END,
            ),
            row(
                "moon",
                "Background service",
                "Keeps working after you close Alfonso.",
                NO_END,
            ),
            note("Alfonso will reopen when installation finishes."),
        ],
    )
    .action("Install CortexKit")
    .skip("Advanced…"),
    page(
        "about",
        "About you",
        "What should I call you?",
        "Your name and the level of detail you prefer go in your profile. You can change them later in Settings.",
        &[
            Part::Pair(&[field("Name", "Alex Rivera"), field("Call me", "Alex")]),
            Part::Pair(&[
                select("Time zone", "Europe / Madrid"),
                field("This computer", "Studio"),
            ]),
            cap("How much detail would you like?"),
            opt(
                "Just the results",
                "Show me the conversation and the answers.",
                false,
            ),
            opt("A little more", "Show me what each assistant is doing.", true),
            opt(
                "Everything",
                "Include the commands and the tools they use.",
                false,
            ),
        ],
    )
    .first(),
    page(
        "account",
        "Your CortexKit account",
        "Just here, or on other devices too?",
        "A CortexKit account connects your computers and phone. It’s separate from the subscriptions that pay for your AI models.",
        &[
            cap("Connect your devices"),
            row(
                "monitor-smartphone",
                "Use Alfonso on your phone",
                "Read chats and answer requests when you’re away.",
                NO_END,
            ),
            row(
                "laptop",
                "Work on another computer",
                "Join your computers to see the same assistants.",
                NO_END,
            ),
            note("You can set up an account later in Computers."),
        ],
    )
    .action("Sign in or join")
    .skip("Use only this computer"),
    page(
        "join",
        "Your CortexKit account",
        "Welcome, Alex.",
        "You’re signed in. If you already have Alfonsos on another computer, bring this one into the same group.",
        &[
            cap("Studio"),
            opt(
                "This is my first computer",
                "Start a new group of computers.",
                true,
            ),
            opt(
                "Join my other computers",
                "You may need another device to approve Studio. Have your recovery key ready.",
                false,
            ),
        ],
    ),
    page(
        "models",
        "Model accounts",
        "Which AI plans do you use?",
        "Sign in once for your assistants. The Credential Vault keeps your sign-ins on this computer.",
        &[
            cap("Your plans"),
            provider("openai", "ChatGPT", "Plus", End::Done("Signed in")),
            provider(
                "anthropic",
                "Claude",
                "Found a sign-in in OpenCode",
                button("Review import…"),
            ),
            provider(
                "google",
                "Gemini",
                "Read about account restrictions first.",
                button("Review…"),
            ),
            row(
                "key-round",
                "Other providers",
                "Use a pay-per-use account.",
                button("Add API key…"),
            ),
            note(
                "By default, assistants leave you 5% of Claude’s five-hour limit and 10% of its weekly limit.",
            ),
        ],
    ),
    page(
        "skip-model",
        "Model accounts",
        "Sign in now or later.",
        "If no model is available when you choose your first assistant, you can come back here. Your progress is saved.",
        &[
            cap("Your plans"),
            provider("openai", "ChatGPT", "", button("Sign in…")),
            provider("anthropic", "Claude", "", button("Sign in…")),
            provider(
                "google",
                "Gemini",
                "Read about account restrictions first.",
                button("Review…"),
            ),
            row("key-round", "Other providers", "", button("Add API key…")),
        ],
    )
    .action("Skip for now"),
    page(
        "import",
        "Model accounts / Import",
        "Move the sign-in for Claude?",
        "This moves the sign-in, not your conversations. You can also keep OpenCode as it is and sign in separately.",
        &[
            provider("anthropic", "Claude", "OpenCode → Credential Vault", NO_END),
            Part::Warning("OpenCode’s old sign-in will stop working. Close OpenCode before moving it."),
            note("When a plan can’t be identified, Alfonso will ask which plan you use."),
        ],
    )
    .action("Move sign-in")
    .skip("Sign in separately"),
    page(
        "google",
        "Model accounts / Google",
        "Before you sign in.",
        "Google may suspend access if you use your account with another app.",
        &[
            provider("google", "Google", "Gemini", NO_END),
            Part::Warning(
                "Signing in can put this account’s access at risk. If Google suspends it, only Google can restore access.",
            ),
            note("You can skip this provider and choose another."),
        ],
    )
    .action("Continue to Google")
    .skip("Skip"),
    page(
        "money",
        "Spending",
        "Who decides when to spend?",
        "Your choice also applies to nightly memory upkeep. You can change it later under Budgets in Analytics.",
        &[
            cap("Automatic use"),
            opt(
                "Use subscriptions only",
                "Don’t use pay-per-use API keys automatically.",
                true,
            ),
            opt(
                "Allow pay-per-use keys",
                "Assistants can use these keys without asking each time.",
                false,
            ),
            Part::Space,
            Part::Field(Field {
                label: "Monthly spending limit · optional",
                value: "No limit set",
                select: false,
                empty: true,
            }),
            note("At the limit, work that needs more money pauses."),
        ],
    ),
    page(
        "local",
        "Local AI engine",
        "Find a file by what it means.",
        "Search can match “holiday plans” with a note about a trip, even if the words are different. The search runs on this computer.",
        &[
            row(
                "monitor-check",
                "Studio can run local search",
                "",
                End::Done("Ready"),
            ),
            row("download", "Search models", "1.2 GB to download", NO_END),
            note(
                "The download can continue while you finish setup. Search will match exact words until the index is ready.",
            ),
        ],
    )
    .action("Download and continue")
    .skip("Not now"),
    page(
        "progress",
        "Local AI engine",
        "The download can finish later.",
        "You can keep setting up Alfonso.",
        &[
            cap("Local search"),
            row(
                "download",
                "420 MB of 1.2 GB",
                "Downloading on Studio",
                button("Cancel"),
            ),
            Part::Track(0.35),
            note("If a computer can’t run the models, search still finds matching words."),
        ],
    ),
    // The levels' sentences are Settings' own, from its recorded reply
    // (`fixtures/config-settings-v1/safety-question-defaults.reply.json`).
    page(
        "safety",
        "Safety level",
        "When should an assistant ask?",
        "Balanced is the starting point. Lowering the level requires your approval in Alfonso.",
        &[
            cap("On Studio"),
            opt(
                "Open",
                "You watch your agents yourself and want almost no questions.",
                false,
            ),
            opt(
                "Balanced",
                "Agents work freely in their own projects. Anything that widens what they can do asks you.",
                true,
            ),
            opt("Careful", "You approve more of what agents start.", false),
            opt(
                "Locked",
                "Agents stay inside the project folder. Almost every change asks you.",
                false,
            ),
            note("Some actions, like deleting backups, always need approval."),
        ],
    ),
    page(
        "phone",
        "Your phone",
        "Stay in touch.",
        "Read and send messages, see how work is going and answer approval requests on your phone.",
        &[
            cap("Pair a phone"),
            row(
                "smartphone",
                "Open Alfonso on your phone",
                "You’ll scan a code on this screen.",
                NO_END,
            ),
            row(
                "shield-check",
                "Approve from your phone",
                "Pairing turns on all supported actions. You can turn individual actions off in Computers.",
                NO_END,
            ),
            row(
                "bell",
                "Choose whether to get alerts",
                "Your phone will ask before sending notifications.",
                NO_END,
            ),
        ],
    )
    .action("Show pairing code")
    .skip("Skip for now"),
    page(
        "backup",
        "Backup",
        "Keep a second copy.",
        "This account has an invitation to cloud backup. Backups are encrypted before they leave Studio.",
        &[
            cap("Where to keep backups"),
            opt(
                "CortexKit cloud",
                "Restore your files on a different computer.",
                false,
            ),
            opt("Local backup", "Choose a folder. No account needed.", false),
            opt(
                "Decide later",
                "You can set this up in Backup & Restore.",
                true,
            ),
            Part::Tip("Cloud backup needs a recovery key. Only you keep it."),
        ],
    ),
    page(
        "recovery",
        "Backup / Recovery key",
        "Keep your recovery key safe.",
        "You need this key to recover access. It isn’t a backup of your files. CortexKit doesn’t keep a copy for you.",
        &[
            cap("Required for cloud backup"),
            opt(
                "Password-protected file",
                "Save the file somewhere you can reach if you lose Studio. Keep the password separately.",
                true,
            ),
            opt(
                "Paper",
                "Write down 24 words and store them safely.",
                false,
            ),
            note("Finish this step before continuing setup."),
        ],
    )
    .action("Create recovery key"),
    page(
        "connections",
        "Connections",
        "What else would help?",
        "You can add these later. Other connections are in the Catalog, where you choose which assistants can use them.",
        &[
            cap("Optional connections"),
            row(
                "search",
                "Web search",
                "Add a search provider’s API key.",
                button("Add key…"),
            ),
            row(
                "git-pull-request",
                "GitHub",
                "Read issues and pull requests. Follow new issues and failed checks.",
                button("Connect…"),
            ),
        ],
    )
    .action("Skip for now"),
    page(
        "first",
        "Your first Alfonso",
        "Who would you like to work with?",
        "Start with one assistant. You can create more later for other projects.",
        &[cap("Choose a starting point"), CHOICES[0], CHOICES[1]],
    )
    .creature("Clio"),
    page(
        "profile",
        "Personal assistant",
        "Meet Alba.",
        "Alba gets a personal project without access to any of your folders.",
        &[
            cap("Choose a creature"),
            Part::Pick(&["Clio", "Alma", "Mae", "Celia", "Theodore"]),
            field("Name", "Alba"),
            Part::Pair(&[select("Workspace", "Personal"), select("Project", "Personal")]),
            row(
                "user-round",
                "Personal assistant",
                "Personal project · No folder",
                button("Configure…"),
            ),
            Part::Pair(&[select("Runner", "Model Runner"), select("Model", "GPT-5.4")]),
        ],
    )
    .creature("Clio"),
    page(
        "hello",
        "Personal assistant",
        "Say hello.",
        "Your first message starts the conversation. You can also create Alba now and write later.",
        &[
            cap("Alba / Personal"),
            row("user-round", "Personal assistant", "Model Runner · GPT-5.4", NO_END),
            Part::Space,
            field(
                "First message · optional",
                "Help me plan the week. Start by asking what I have on my calendar.",
            ),
            note("This creates the Personal workspace and project, then opens Alba’s chat."),
        ],
    )
    .action("Create Alba and send")
    .creature("Clio"),
    page(
        "waiting",
        "Personal assistant",
        "Choose a model to start.",
        "Setup is saved. You don’t need to start over.",
        &[
            cap("Alba / Personal"),
            Part::Tip(
                "There’s no model available on Studio yet. Sign in to a model account or come back when a model is available.",
            ),
            note("Your first message hasn’t been sent."),
        ],
    )
    .action("Model accounts…")
    .skip("Check again")
    .creature("Clio"),
    page(
        "return",
        "Alfonso",
        "Welcome back, Alex.",
        "There are no active Alfonsos on your computers. Start a new one or open a conversation you kept.",
        &[
            cap("New Alfonso"),
            CHOICES[0],
            CHOICES[1],
            row(
                "archive",
                "Previous conversations",
                "Read chats from archived Alfonsos.",
                button("View archive"),
            ),
        ],
    )
    .skip("Open Settings")
    .first()
    .creature("Alma"),
    // The project alternative follows the personal assistant path.
    page(
        "project",
        "Project Alfonso",
        "Where are the files?",
        "A project Alfonso works in a folder. You choose which folder it can use.",
        &[
            select("Workspace", "Studio projects"),
            opt(
                "Use a folder on Studio",
                "Choose an existing folder on this computer.",
                true,
            ),
            opt("New empty folder", "Start a new Git repository.", false),
            opt(
                "Copy a repository",
                "From GitHub or a public HTTPS address.",
                false,
            ),
        ],
    )
    .action("Choose folder…"),
    page(
        "parent",
        "Project Alfonso",
        "Choose a workspace folder.",
        "Choose once for Studio projects. New project folders will go inside it on this computer.",
        &[
            cap("Studio projects"),
            row("folder", "Projects", "Home / Projects", button("Change…")),
            note("Approving the workspace folder is separate from adding a project."),
        ],
    )
    .action("Approve workspace folder"),
    page(
        "empty",
        "Project Alfonso",
        "Start a new project.",
        "The folder will contain an empty Git repository. It won’t replace an existing folder.",
        &[
            cap("Studio projects"),
            field("Name", "Weather"),
            place("Home / Projects / Weather"),
            ADD_NOTE,
        ],
    )
    .action("Add"),
    page(
        "github",
        "Project Alfonso",
        "Copy from GitHub.",
        "Choose a repository the CortexKit GitHub App can access. The original stays on GitHub.",
        &[
            Part::Pair(&[opt("GitHub", "", true), opt("Public address", "", false)]),
            select("GitHub account", "Studio team"),
            select("Repository", "studio-team / weather"),
            field("Folder name", "weather"),
            place("Home / Projects / weather"),
            ADD_NOTE,
        ],
    )
    .action("Add"),
    page(
        "public",
        "Project Alfonso",
        "Copy a public repository.",
        "Use an HTTPS address that works without signing in. Don’t include a password or access token.",
        &[
            Part::Pair(&[opt("GitHub", "", false), opt("Public address", "", true)]),
            field(
                "Public HTTPS address",
                "https://example.org/studio/weather.git",
            ),
            field("Folder name", "weather"),
            place("Home / Projects / weather"),
            ADD_NOTE,
        ],
    )
    .action("Add"),
    page(
        "clone",
        "Project Alfonso",
        "Copying weather…",
        "You can cancel while the files are being copied. You’ll choose the project’s Alfonso once they’re ready.",
        &[
            cap("Studio projects"),
            row(
                "download",
                "Copying from GitHub",
                "studio-team / weather",
                NO_END,
            ),
            Part::Track(0.35),
            note("350 of 1,000 objects · 12 MB received"),
            place("Home / Projects / weather"),
        ],
    )
    .action("Cancel copy"),
    page(
        "exists",
        "Project Alfonso",
        "Choose another name.",
        "The existing folder and its files haven’t changed.",
        &[
            cap("Studio projects"),
            Part::Warning("A folder named weather already exists in Projects."),
            field("Folder name", "weather-station"),
            place("Home / Projects / weather-station"),
            ADD_NOTE,
        ],
    )
    .action("Add"),
];
