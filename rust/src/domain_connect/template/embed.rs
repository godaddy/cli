//! The HTML a provider adds to a page so customers can apply a submitted
//! template from there: a script, and a component filled in from the template.

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use super::common::Template;

/// The script that defines the component. This is the only place it is written.
const SCRIPT_URL: &str = "https://img1.wsimg.com/DCCDomainsWeb/DomainsManagement/gd-domain-connect/0.1.8/gd-domain-connect.js";

/// Stand in for what only the page knows: which customer domain to connect.
const DOMAIN_PLACEHOLDER: &str = "your custom domain to connect";
const HOST_PLACEHOLDER: &str = "your subdomain to connect";

/// Variables every template can use without being given a value: they come
/// from the domain the template is applied to.
const BUILT_IN: [&str; 3] = ["domain", "host", "fqdn"];

/// The variables a page has to supply, in the order the records first use
/// them. A variable is the text between a pair of `%` signs in a record value.
fn variables(template: &Template) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let records = template.get("records").and_then(Value::as_array);
    for record in records.into_iter().flatten().filter_map(Value::as_object) {
        for text in record.values().filter_map(Value::as_str) {
            let mut pieces = text.split('%');
            // The text before the first sign. After it the pieces alternate:
            // a name, then the text up to the next name. A sign that is never
            // closed leaves a name with nothing after it, which is no name.
            pieces.next();
            while let (Some(name), Some(_)) = (pieces.next(), pieces.next()) {
                let supplied = !name.is_empty() && !BUILT_IN.contains(&name);
                if supplied && !names.iter().any(|known| known == name) {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names
}

/// `{"name":"%name%"}` for each variable, in the order given. Each value
/// marks where the page puts its own.
struct Params<'a>(&'a [String]);

impl Serialize for Params<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|name| (name, format!("%{name}%"))))
    }
}

/// Escapes `value` for an HTML attribute wrapped in `quote`.
fn attribute(value: &str, quote: char) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '"' if quote == '"' => escaped.push_str("&quot;"),
            '\'' if quote == '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// The script tag and the component for `template`, with only the attributes
/// the component cannot work without. `None` when the template does not name
/// its provider and service.
pub(super) fn html(template: &Template) -> Option<Value> {
    let id = |key: &str| {
        template
            .get(key)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
    };
    let (provider_id, service_id) = (id("providerId")?, id("serviceId")?);

    let mut attributes = vec![format!("domain=\"{DOMAIN_PLACEHOLDER}\"")];
    // A template made for subdomains only cannot be applied without one.
    if template.get("hostRequired").and_then(Value::as_bool) == Some(true) {
        attributes.push(format!("host=\"{HOST_PLACEHOLDER}\""));
    }
    attributes.push(format!("provider-id=\"{}\"", attribute(provider_id, '"')));
    attributes.push(format!("service-id=\"{}\"", attribute(service_id, '"')));
    let variables = variables(template);
    if !variables.is_empty() {
        let params = serde_json::to_string(&Params(&variables)).ok()?;
        attributes.push(format!("params='{}'", attribute(&params, '\'')));
    }

    Some(json!({
        "script": format!("<script src=\"{SCRIPT_URL}\"></script>"),
        "component": format!(
            "<gd-domain-connect\n  {}>\n</gd-domain-connect>",
            attributes.join("\n  ")
        ),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(value: Value) -> Template {
        value.as_object().cloned().expect("template fixture")
    }

    fn component(value: Value) -> String {
        let embed = html(&template(value)).expect("embed");
        embed["component"].as_str().expect("component").to_owned()
    }

    #[test]
    fn the_component_carries_the_ids_and_one_param_for_each_variable() {
        // Three variables; `dkimSuffix` is used twice and listed once.
        let component = component(json!({
            "providerId": "acme.com",
            "serviceId": "site",
            "records": [
                { "type": "A", "host": "@", "pointsTo": "%v1%", "ttl": 3600 },
                { "type": "CNAME", "host": "www", "pointsTo": "@", "ttl": 3600 },
                { "type": "CNAME", "host": "_acme-challenge", "pointsTo": "%dcv%", "ttl": 3600 },
                { "type": "CNAME", "host": "s1._domainkey",
                  "pointsTo": "s1.dkim.%dkimSuffix%.acme.com", "ttl": 3600 },
                { "type": "CNAME", "host": "s2._domainkey",
                  "pointsTo": "s2.dkim.%dkimSuffix%.acme.com", "ttl": 3600 }
            ]
        }));

        assert_eq!(
            component,
            "<gd-domain-connect\n  \
             domain=\"your custom domain to connect\"\n  \
             provider-id=\"acme.com\"\n  \
             service-id=\"site\"\n  \
             params='{\"v1\":\"%v1%\",\"dcv\":\"%dcv%\",\"dkimSuffix\":\"%dkimSuffix%\"}'>\n\
             </gd-domain-connect>"
        );
    }

    #[test]
    fn a_template_without_variables_has_no_params() {
        let component = component(json!({
            "providerId": "acme.com",
            "serviceId": "email",
            "records": [
                { "type": "CNAME", "host": "k1._domainkey", "pointsTo": "k1.acme.com", "ttl": 3600 },
                { "type": "TXT", "host": "_dmarc", "data": "v=DMARC1; p=none;", "ttl": 3600 }
            ]
        }));

        assert_eq!(
            component,
            "<gd-domain-connect\n  \
             domain=\"your custom domain to connect\"\n  \
             provider-id=\"acme.com\"\n  \
             service-id=\"email\">\n\
             </gd-domain-connect>"
        );
    }

    #[test]
    fn only_a_closed_pair_of_signs_in_a_record_names_a_variable() {
        let names = variables(&template(json!({
            "providerId": "acme.com",
            "serviceId": "svc",
            // Not a record value, so not a variable.
            "description": "Saves %nothing% at all",
            "records": [
                // Filled in from the domain itself, never by the page.
                { "type": "CNAME", "host": "%host%", "pointsTo": "%fqdn%.%domain%.acme.com" },
                // One sign alone, an empty name, and a number are no names.
                { "type": "TXT", "host": "@", "data": "half=50%", "ttl": 600 },
                { "type": "TXT", "host": "@", "data": "a%%b", "ttl": 600 },
                { "type": "TXT", "host": "@", "data": "id=%token%; half=50%", "ttl": "%ttl%" },
                { "type": "SRV", "name": "@", "target": "%token%", "port": "%port%" }
            ]
        })));

        // Within a record the values are read in the order of their keys.
        assert_eq!(names, ["token", "ttl", "port"]);
    }

    #[test]
    fn a_template_that_needs_a_host_gets_a_host_attribute() {
        let with_host = component(json!({
            "providerId": "acme.com", "serviceId": "shop", "hostRequired": true,
            "records": []
        }));
        assert!(
            with_host.contains(
                "domain=\"your custom domain to connect\"\n  host=\"your subdomain to connect\""
            ),
            "{with_host}"
        );

        let without = component(json!({
            "providerId": "acme.com", "serviceId": "shop", "hostRequired": false,
            "records": []
        }));
        assert!(!without.contains("host="), "{without}");
    }

    #[test]
    fn values_are_escaped_for_the_attribute_they_sit_in() {
        let component = component(json!({
            "providerId": "a\"b<c&d.com",
            "serviceId": "it's",
            "records": [{ "type": "TXT", "host": "@", "data": "%it's \"x\" & <y>%" }]
        }));

        assert!(
            component.contains("provider-id=\"a&quot;b&lt;c&amp;d.com\""),
            "{component}"
        );
        // The other kind of quote is left alone, so the JSON stays readable.
        assert!(component.contains("service-id=\"it's\""), "{component}");
        assert!(
            component.contains(
                "params='{\"it&#39;s \\\"x\\\" &amp; &lt;y>\":\"%it&#39;s \\\"x\\\" &amp; &lt;y>%\"}'"
            ),
            "{component}"
        );
    }

    #[test]
    fn the_script_tag_loads_the_component() {
        let embed = html(&template(
            json!({ "providerId": "acme.com", "serviceId": "svc" }),
        ))
        .expect("embed");

        assert_eq!(
            embed["script"],
            format!("<script src=\"{SCRIPT_URL}\"></script>")
        );
        assert!(SCRIPT_URL.starts_with("https://"), "{SCRIPT_URL}");
        assert!(
            SCRIPT_URL.ends_with("/gd-domain-connect.js"),
            "{SCRIPT_URL}"
        );
    }

    #[test]
    fn a_template_that_does_not_name_its_provider_and_service_has_no_snippet() {
        for incomplete in [
            json!({ "serviceId": "svc" }),
            json!({ "providerId": "acme.com" }),
            json!({ "providerId": "", "serviceId": "svc" }),
            json!({ "providerId": 7, "serviceId": "svc" }),
        ] {
            assert!(
                html(&template(incomplete.clone())).is_none(),
                "{incomplete}"
            );
        }
    }
}
