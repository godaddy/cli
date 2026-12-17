//! Interactive prompts for a template's optional settings, asked by
//! `template init` and `template create` when `--advanced` is given.

use std::io::Write;
use std::sync::Arc;

use cli_engine::prompt::{Prompter, TextValidator};

use super::init::{
    DEFAULT_SYNC_PUB_KEY_DOMAIN, InitArgs, check_logo_url, check_sync_pub_key_domain,
};
use super::types::Template;
use crate::error::GddyError;

/// Said once, above the first question.
const SETTINGS_GUIDANCE: &str = "The next questions are optional. Press Enter to leave a setting \
     out, or to keep the value shown.";

/// The entry that leaves a true-or-false setting out. It comes first, where
/// the cursor starts, so Enter skips the question as it does a typed one.
const SKIP: &str = "(skip)";

/// Checks a typed answer and returns it in the form the template stores.
type Check = fn(&str) -> Result<String, GddyError>;

fn any_text(answer: &str) -> Result<String, GddyError> {
    Ok(answer.to_owned())
}

fn logo_url(answer: &str) -> Result<String, GddyError> {
    check_logo_url(answer).map(|()| answer.to_owned())
}

/// Where an answer goes, which decides how its question is asked.
enum Slot<'a> {
    /// Typed text, left out when the answer is blank.
    Text(&'a mut Option<String>, Check),
    /// True or false, picked from a list.
    Switch(&'a mut Option<bool>),
    /// Typed text that always has a value: the question shows the default,
    /// and a blank answer keeps it.
    Defaulted(&'a mut String, &'static str, Check),
}

impl Slot<'_> {
    /// Whether a flag already gave the setting, so it is not asked for.
    fn given(&self) -> bool {
        match self {
            Self::Text(value, _) => value.is_some(),
            Self::Switch(value) => value.is_some(),
            Self::Defaulted(value, default, _) => value.as_str() != *default,
        }
    }
}

/// Every optional setting, by the ID of the flag that sets it, in the order
/// asked. That is the order `--help` lists the flags in, except that `shared`
/// follows the setting its help line refers to.
fn slots(template: &mut Template) -> Vec<(&'static str, Slot<'_>)> {
    vec![
        (
            "description",
            Slot::Text(&mut template.description, any_text),
        ),
        ("logo_url", Slot::Text(&mut template.logo_url, logo_url)),
        (
            "variable_description",
            Slot::Text(&mut template.variable_description, any_text),
        ),
        (
            "sync_pub_key_domain",
            Slot::Defaulted(
                &mut template.sync_pub_key_domain,
                DEFAULT_SYNC_PUB_KEY_DOMAIN,
                check_sync_pub_key_domain,
            ),
        ),
        (
            "sync_redirect_domain",
            Slot::Text(&mut template.sync_redirect_domain, any_text),
        ),
        ("sync_block", Slot::Switch(&mut template.sync_block)),
        (
            "shared_provider_name",
            Slot::Switch(&mut template.shared_provider_name),
        ),
        ("shared", Slot::Switch(&mut template.shared)),
        (
            "shared_service_name",
            Slot::Switch(&mut template.shared_service_name),
        ),
        ("multi_instance", Slot::Switch(&mut template.multi_instance)),
        ("warn_phishing", Slot::Switch(&mut template.warn_phishing)),
        ("host_required", Slot::Switch(&mut template.host_required)),
    ]
}

/// The question for a setting: its flag's help line, marked optional, in the
/// form the engine asks a missing flag in. A true-or-false setting is picked
/// from a list that shows both choices, so the help line's own mention of
/// them is dropped.
fn question(flags: &clap::Command, id: &str) -> String {
    let help = flags
        .get_arguments()
        .find(|arg| arg.get_id().as_str() == id)
        .and_then(clap::Arg::get_help)
        .map(ToString::to_string)
        .unwrap_or_default();
    let help = help
        .trim_end_matches('.')
        .trim_end_matches(" (true or false)");
    format!("{help} (optional):")
}

/// Asks for typed text. `None` means the answer was blank and no default
/// stood in for it.
fn ask_text(
    prompter: &dyn Prompter,
    question: &str,
    default: Option<&str>,
    check: Check,
) -> cli_engine::Result<Option<String>> {
    // A bad value is explained and asked again instead of ending the session.
    let validator: TextValidator = Arc::new(move |input: &str| {
        if input.is_empty() {
            return Ok(());
        }
        check(input)
            .map(|_| ())
            .map_err(|problem| problem.to_string())
    });
    let answer = prompter.text(question, default, Some(validator))?;
    if answer.is_empty() {
        return Ok(None);
    }
    check(&answer).map(Some).map_err(GddyError::into_cli_error)
}

fn ask_switch(prompter: &dyn Prompter, question: &str) -> cli_engine::Result<Option<bool>> {
    let options = [SKIP, "true", "false"].map(str::to_owned);
    Ok(match prompter.select(question, &options)? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    })
}

/// Asks for each optional setting that no flag gave, under a line of guidance
/// written to `notice`. A skipped setting stays out of the template.
pub(super) fn prompt_settings(
    prompter: &dyn Prompter,
    notice: &mut dyn Write,
    template: &mut Template,
) -> cli_engine::Result<()> {
    let asked: Vec<_> = slots(template)
        .into_iter()
        .filter(|(_, slot)| !slot.given())
        .collect();
    if asked.is_empty() {
        return Ok(());
    }
    // A failure to write the line is ignored: the questions still make sense
    // without it.
    drop(writeln!(notice, "\n{SETTINGS_GUIDANCE}"));
    let flags = <InitArgs as clap::Args>::augment_args(clap::Command::new("init"));
    for (id, slot) in asked {
        let question = question(&flags, id);
        match slot {
            Slot::Text(value, check) => *value = ask_text(prompter, &question, None, check)?,
            Slot::Switch(value) => *value = ask_switch(prompter, &question)?,
            Slot::Defaulted(value, default, check) => {
                if let Some(answer) = ask_text(prompter, &question, Some(default), check)? {
                    *value = answer;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use cli_engine::prompt::{Answer, ScriptedPrompter};

    use super::*;

    /// How many settings are typed and how many are picked from a list.
    const TYPED: usize = 5;
    const PICKED: usize = 7;

    fn template() -> Template {
        Template::from_basic_inputs(
            "acme.com".to_owned(),
            "Acme".to_owned(),
            "email".to_owned(),
            "Email".to_owned(),
            DEFAULT_SYNC_PUB_KEY_DOMAIN.to_owned(),
            None,
        )
    }

    /// Runs the questions and returns what was written above them.
    fn ask(prompter: &ScriptedPrompter, template: &mut Template) -> cli_engine::Result<String> {
        let mut notice = Vec::new();
        prompt_settings(prompter, &mut notice, template)?;
        Ok(String::from_utf8_lossy(&notice).into_owned())
    }

    /// Enter at every question.
    fn all_skipped() -> Vec<Answer> {
        let mut answers = vec![Answer::text(""); TYPED];
        answers.extend(vec![Answer::Select(0); PICKED]);
        answers
    }

    #[test]
    fn every_setting_is_asked_as_its_flag_s_help_line_marked_optional() {
        let prompter = ScriptedPrompter::new(all_skipped());
        let mut template = template();

        let notice = ask(&prompter, &mut template).expect("settings");

        assert_eq!(notice, format!("\n{SETTINGS_GUIDANCE}\n"));
        assert_eq!(prompter.remaining(), 0);
        let asked = prompter.transcript();
        assert_eq!(asked.len(), TYPED + PICKED, "{asked:?}");
        assert_eq!(
            asked[0],
            "What the template sets up, like \"Points your domain at Acme hosting\" (optional):"
        );
        assert_eq!(
            asked[5],
            "Turn off the in-browser (synchronous) setup flow for this template (optional):"
        );
        for question in &asked {
            // A flag without a help line would leave only the marker.
            assert!(question.len() > " (optional):".len(), "{question:?}");
            assert!(question.ends_with(" (optional):"), "{question:?}");
            assert!(!question.contains("true or false"), "{question:?}");
            assert!(question.is_ascii(), "{question:?}");
        }
        assert!(notice.is_ascii(), "{notice}");
    }

    #[test]
    fn a_skipped_setting_stays_out_of_the_template() {
        let prompter = ScriptedPrompter::new(all_skipped());
        let mut template = template();

        ask(&prompter, &mut template).expect("settings");

        // Only what the template had before the questions is written.
        assert_eq!(
            serde_json::to_value(&template).expect("serialize"),
            serde_json::json!({
                "providerId": "acme.com",
                "providerName": "Acme",
                "serviceId": "email",
                "serviceName": "Email",
                "version": 1,
                "syncPubKeyDomain": DEFAULT_SYNC_PUB_KEY_DOMAIN,
                "records": [],
            })
        );
    }

    #[test]
    fn answers_are_written_to_the_template() {
        let prompter = ScriptedPrompter::new([
            Answer::text("Mail setup"),
            Answer::text("https://acme.com/logo.svg"),
            Answer::text("ip: your server's IPv4 address"),
            Answer::text("Keys.Acme.com"),
            Answer::text("acme.com,app.acme.com"),
            Answer::Select(2),
            Answer::Select(1),
            Answer::Select(1),
            Answer::Select(2),
            Answer::Select(1),
            Answer::Select(0),
            Answer::Select(2),
        ]);
        let mut template = template();

        ask(&prompter, &mut template).expect("settings");

        assert_eq!(prompter.remaining(), 0);
        assert_eq!(template.description.as_deref(), Some("Mail setup"));
        assert_eq!(
            template.logo_url.as_deref(),
            Some("https://acme.com/logo.svg")
        );
        assert_eq!(
            template.variable_description.as_deref(),
            Some("ip: your server's IPv4 address")
        );
        // Written in lowercase, as the flag writes it.
        assert_eq!(template.sync_pub_key_domain, "keys.acme.com");
        assert_eq!(
            template.sync_redirect_domain.as_deref(),
            Some("acme.com,app.acme.com")
        );
        assert_eq!(template.sync_block, Some(false));
        assert_eq!(template.shared_provider_name, Some(true));
        assert_eq!(template.shared, Some(true));
        assert_eq!(template.shared_service_name, Some(false));
        assert_eq!(template.multi_instance, Some(true));
        assert_eq!(template.warn_phishing, None);
        assert_eq!(template.host_required, Some(false));
    }

    #[test]
    fn a_setting_a_flag_gave_is_not_asked_for() {
        let mut template = template();
        template.description = Some("Mail setup".to_owned());
        template.sync_pub_key_domain = "keys.acme.com".to_owned();
        template.multi_instance = Some(false);
        // Three typed and six picked questions are left.
        let mut answers = vec![Answer::text(""); TYPED - 2];
        answers.extend(vec![Answer::Select(0); PICKED - 1]);
        let prompter = ScriptedPrompter::new(answers);

        ask(&prompter, &mut template).expect("settings");

        assert_eq!(prompter.remaining(), 0);
        let asked = prompter.transcript().join("\n");
        for given in ["What the template sets up", "signing key", "more than once"] {
            assert!(!asked.contains(given), "asked for {given}: {asked}");
        }
        assert_eq!(template.description.as_deref(), Some("Mail setup"));
        assert_eq!(template.sync_pub_key_domain, "keys.acme.com");
        assert_eq!(template.multi_instance, Some(false));
    }

    #[test]
    fn nothing_is_said_or_asked_when_flags_gave_every_setting() {
        let mut template = template();
        template.description = Some("Mail setup".to_owned());
        template.logo_url = Some("https://acme.com/logo.svg".to_owned());
        template.variable_description = Some("ip: an address".to_owned());
        template.sync_pub_key_domain = "keys.acme.com".to_owned();
        template.sync_redirect_domain = Some("acme.com".to_owned());
        for switch in [
            &mut template.sync_block,
            &mut template.shared,
            &mut template.shared_provider_name,
            &mut template.shared_service_name,
            &mut template.multi_instance,
            &mut template.warn_phishing,
            &mut template.host_required,
        ] {
            *switch = Some(true);
        }
        let prompter = ScriptedPrompter::new([]);

        let notice = ask(&prompter, &mut template).expect("settings");

        assert_eq!(notice, "");
        assert!(prompter.transcript().is_empty());
    }

    #[test]
    fn a_bad_answer_is_explained_and_asked_again() {
        // The logo is refused once and the signing key domain once. Enter
        // then keeps the signing key domain's default.
        let mut answers = vec![
            Answer::text(""),
            Answer::text("logo.gif"),
            Answer::text("https://acme.com/logo.png"),
            Answer::text(""),
            Answer::text("not a domain"),
            Answer::text(""),
            Answer::text(""),
        ];
        answers.extend(vec![Answer::Select(0); PICKED]);
        let prompter = ScriptedPrompter::new(answers);
        let mut template = template();

        ask(&prompter, &mut template).expect("settings");

        assert_eq!(prompter.remaining(), 0);
        assert_eq!(
            template.logo_url.as_deref(),
            Some("https://acme.com/logo.png")
        );
        assert_eq!(template.sync_pub_key_domain, DEFAULT_SYNC_PUB_KEY_DOMAIN);
        let asked = prompter.transcript().join("\n");
        assert!(asked.contains("must be an http or https link"), "{asked}");
        assert!(asked.contains("must be a domain name"), "{asked}");
    }

    #[test]
    fn cancelling_a_question_stops_the_command() {
        let prompter = ScriptedPrompter::new([Answer::text("Mail setup"), Answer::Cancel]);
        let mut template = template();

        let err = ask(&prompter, &mut template).expect_err("cancelled");

        assert_eq!(
            cli_engine::exit_code_for_error(&err),
            cli_engine::prompt::CANCELLED_EXIT_CODE,
            "{err}"
        );
    }
}
