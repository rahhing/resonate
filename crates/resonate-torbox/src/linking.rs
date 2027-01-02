use std::{
    fmt, thread,
    time::{Duration, Instant},
};

use resonate_fetch::{Patience, Trusted, asking_agent, followed};
use serde::Deserialize;
use serde_json::Value;
use ureq::{
    Agent, Body,
    http::{self, Response, header::CONTENT_TYPE},
};

use crate::{
    Answer, Error, HOSTED_API, JSON, LARGEST_REFUSAL, Op, Result, TOO_MANY_REQUESTS, VERSION_ROUTE,
    refused, unanswered,
};

const ASKED_IN_THE_NAME_OF: &str = "Resonate";
const ASKED_EVERY_AT_LEAST: Duration = Duration::from_secs(2);
const WAITED_IN_SLICES_OF: Duration = Duration::from_millis(100);
const SLOWED_BY: u32 = 2;
const NOT_FOUND: u16 = 404;
const FIRST_FAILING_STATUS: u16 = 500;
const PAGES_HOST: &str = "torbox.app";
const STILL_UNAPPROVED: &str = "DEVICE_CODE_NOT_USED";
const SPENT_OR_FORGOTTEN: [&str; 2] = ["DEVICE_CODE_USED", "ITEM_NOT_FOUND"];

#[derive(Clone, PartialEq, Eq)]
pub struct LinkCode {
    device_code: String,
    pub code: String,
    pub page: String,
    pub address: String,
    pub asked_every: Duration,
    pub lasts: Duration,
}

impl fmt::Debug for LinkCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LinkCode")
            .field("device_code", &"<withheld>")
            .field("code", &self.code)
            .field("page", &self.page)
            .field("address", &self.address)
            .field("asked_every", &self.asked_every)
            .field("lasts", &self.lasts)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct LinkedKey(String);

impl LinkedKey {
    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for LinkedKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LinkedKey(<withheld>)")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Approval {
    Waiting,
    Linked(LinkedKey),
    Lapsed,
}

#[derive(Deserialize)]
struct Begun {
    device_code: String,
    code: String,
    verification_url_complete: String,
    friendly_verification_url: String,
    interval: u64,
    expires_in: u64,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

fn is_torboxs_page(page: &str) -> bool {
    let Ok(uri) = page.parse::<http::Uri>() else {
        return false;
    };
    let Some(authority) = uri.authority() else {
        return false;
    };
    let host = authority.host();
    let is_torboxs = host == PAGES_HOST
        || host
            .strip_suffix(PAGES_HOST)
            .is_some_and(|rest| rest.ends_with('.'));

    uri.scheme_str() == Some("https")
        && !authority.as_str().contains('@')
        && authority.port().is_none()
        && is_torboxs
}

fn answer_of(op: Op, response: Response<Body>) -> Result<Answer> {
    let bytes = response
        .into_body()
        .with_config()
        .limit(LARGEST_REFUSAL)
        .read_to_vec()
        .map_err(|error| unanswered(op, error))?;

    if bytes.is_empty() {
        return Ok(Answer::default());
    }
    serde_json::from_slice(&bytes).map_err(|error| {
        tracing::debug!(%error, ?op, "a TorBox link answer was not the document expected");
        Error::Unreadable { op }
    })
}

fn the_key_in(data: Option<Value>) -> Result<LinkedKey> {
    let op = Op::LinkAsked;
    let Token { access_token } = data
        .and_then(|data| serde_json::from_value(data).ok())
        .ok_or(Error::Unreadable { op })?;
    let key = access_token.trim();

    if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Error::Unreadable { op });
    }
    Ok(LinkedKey(key.to_owned()))
}

fn waited_out(wait: Duration, until: Instant, stopping: &dyn Fn() -> bool) -> bool {
    let waking = Instant::now().checked_add(wait).unwrap_or(until).min(until);

    while Instant::now() < waking {
        if stopping() {
            return false;
        }
        thread::sleep(WAITED_IN_SLICES_OF.min(waking.saturating_duration_since(Instant::now())));
    }
    !stopping()
}

pub struct Linking {
    api: String,
    asking: Agent,
}

impl fmt::Debug for Linking {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Linking")
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

impl Default for Linking {
    fn default() -> Self {
        Self::at(HOSTED_API)
    }
}

impl Linking {
    pub fn at(api: &str) -> Self {
        Self {
            api: api.trim_end_matches('/').to_owned(),
            asking: asking_agent(Patience::default(), Trusted::BuiltInRoots),
        }
    }

    fn route(&self, route: &str) -> String {
        format!("{}{VERSION_ROUTE}/user/auth/device/{route}", self.api)
    }

    pub fn begun(&self) -> Result<LinkCode> {
        let op = Op::LinkBegun;
        let url = self.route(&format!("start?app={ASKED_IN_THE_NAME_OF}"));
        let response = followed(&url, |url| self.asking.get(url).call())
            .map_err(|error| unanswered(op, error))?;
        let status = response.status().as_u16();

        let Answer {
            success,
            error,
            data,
        } = answer_of(op, response)?;

        if !(200..300).contains(&status) || !success {
            return Err(refused(op, status, error.as_deref()));
        }

        let begun: Begun = data
            .and_then(|data| serde_json::from_value(data).ok())
            .ok_or(Error::Unreadable { op })?;

        if begun.code.trim().is_empty()
            || begun.device_code.is_empty()
            || !is_torboxs_page(&begun.verification_url_complete)
            || begun.friendly_verification_url.trim().is_empty()
        {
            return Err(Error::Unreadable { op });
        }

        Ok(LinkCode {
            device_code: begun.device_code,
            code: begun.code.trim().to_owned(),
            page: begun.verification_url_complete,
            address: begun
                .friendly_verification_url
                .trim()
                .trim_start_matches("https://")
                .trim_end_matches('/')
                .to_owned(),
            asked_every: Duration::from_secs(begun.interval).max(ASKED_EVERY_AT_LEAST),
            lasts: Duration::from_secs(begun.expires_in),
        })
    }

    pub fn asked(&self, code: &LinkCode) -> Result<Approval> {
        let op = Op::LinkAsked;
        let body = serde_json::json!({ "device_code": code.device_code }).to_string();

        let response = self
            .asking
            .post(self.route("token"))
            .header(CONTENT_TYPE, JSON)
            .send(body.as_bytes())
            .map_err(|error| unanswered(op, error))?;
        let status = response.status().as_u16();
        let Answer {
            success,
            error,
            data,
        } = answer_of(op, response)?;

        if (200..300).contains(&status) && success {
            return the_key_in(data).map(Approval::Linked);
        }

        match error.as_deref() {
            Some(STILL_UNAPPROVED) => Ok(Approval::Waiting),
            Some(code) if SPENT_OR_FORGOTTEN.contains(&code) => Ok(Approval::Lapsed),
            _ if status == NOT_FOUND => Ok(Approval::Lapsed),
            code => Err(refused(op, status, code)),
        }
    }

    pub fn linked(
        &self,
        code: &LinkCode,
        stopping: &dyn Fn() -> bool,
    ) -> Result<Option<LinkedKey>> {
        let began = Instant::now();
        let until = began.checked_add(code.lasts).unwrap_or(began);
        let mut every = code.asked_every;

        loop {
            if !waited_out(every, until, stopping) {
                return Ok(None);
            }
            if Instant::now() >= until {
                return Err(Error::LinkLapsed);
            }

            match self.asked(code) {
                Ok(Approval::Linked(key)) => return Ok(Some(key)),
                Ok(Approval::Waiting) => {}
                Ok(Approval::Lapsed) => return Err(Error::LinkLapsed),

                Err(Error::Refused { status, .. }) if status == TOO_MANY_REQUESTS => {
                    every = every.saturating_mul(SLOWED_BY);
                }

                Err(Error::Refused { status, .. }) if status >= FIRST_FAILING_STATUS => {
                    tracing::debug!(status, "TorBox failed while a link was awaited");
                }

                Err(error @ Error::Unreached { .. }) => {
                    tracing::debug!(%error, "TorBox went unreached while a link was awaited");
                }

                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_torboxs_own_pages_over_https_are_opened() {
        assert!(is_torboxs_page("https://torbox.app/link?code=AB12"));
        assert!(is_torboxs_page("https://www.torbox.app/link"));

        assert!(!is_torboxs_page("http://torbox.app/link"));
        assert!(!is_torboxs_page("https://nottorbox.app/link"));
        assert!(!is_torboxs_page(
            "https://torbox.app.elsewhere.example/link"
        ));
        assert!(!is_torboxs_page("https://someone@torbox.app/link"));
        assert!(!is_torboxs_page("https://torbox.app:8443/link"));
        assert!(!is_torboxs_page("javascript:alert(1)"));
    }
}
