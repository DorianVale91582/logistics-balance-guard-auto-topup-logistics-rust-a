use std::fmt;

pub const BASE_URL: &str = "https://api.infrai.cc/v1";

#[derive(Debug, Clone, PartialEq)]
pub enum ShipmentEvent {
    Dispatched { shipment_id: String },
    Delivered { shipment_id: String, proof_object: String },
    Exception { shipment_id: String, reason: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum ServiceError {
    MissingKey,
    Infrai { code: String, message: String },
    Transport(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKey => write!(f, "INFRAI_API_KEY is required"),
            Self::Infrai { code, message } => write!(f, "Infrai {code}: {message}"),
            Self::Transport(message) => write!(f, "transport: {message}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: &'static str,
    pub path: String,
    pub body: Option<String>,
    pub authorization: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Envelope {
    pub ok: bool,
    pub data: String,
    pub error: Option<(String, String)>,
}

#[derive(Clone)]
pub struct InfraiClient {
    key: String,
    pub base_url: &'static str,
}

impl InfraiClient {
    pub fn from_env() -> Result<Self, ServiceError> {
        let key = std::env::var("INFRAI_API_KEY").map_err(|_| ServiceError::MissingKey)?;
        Ok(Self { key, base_url: BASE_URL })
    }

    pub fn balance_request(&self) -> Request {
        self.request("GET", "/account/balance", None)
    }

    pub fn autorecharge_request(&self, trigger_balance: f64, recharge_amount: f64) -> Request {
        let body = format!("{{\"trigger_balance\":{trigger_balance},\"recharge_amount\":{recharge_amount}}}");
        self.request("PUT", "/account/autorecharge/configure", Some(body))
    }

    pub fn email_request(&self, to: &str, subject: &str, body: &str) -> Request {
        let body = format!("{{\"to\":\"{to}\",\"subject\":\"{subject}\",\"body\":\"{body}\"}}");
        self.request("POST", "/email/send", Some(body))
    }

    fn request(&self, method: &'static str, path: &str, body: Option<String>) -> Request {
        Request { method, path: format!("/v1{path}"), body, authorization: format!("Bearer {}", self.key) }
    }

    pub fn decode_envelope(&self, ok: bool, data: &str, error: Option<(&str, &str)>) -> Result<String, ServiceError> {
        if ok { return Ok(data.to_owned()); }
        let (code, message) = error.unwrap_or(("UNKNOWN", "request rejected"));
        Err(ServiceError::Infrai { code: code.to_owned(), message: message.to_owned() })
    }

    fn decode_response(&self, body: &str) -> Result<String, ServiceError> {
        let envelope: serde_json::Value = serde_json::from_str(body)
            .map_err(|error| ServiceError::Transport(format!("invalid response envelope: {error}")))?;
        let ok = envelope.get("ok").and_then(serde_json::Value::as_bool)
            .ok_or_else(|| ServiceError::Transport("response envelope is missing ok".into()))?;
        let data = envelope.get("data").map(|value| match value {
            serde_json::Value::String(value) => value.clone(),
            value => value.to_string(),
        }).unwrap_or_default();
        let error = envelope.get("error").and_then(|value| {
            Some((value.get("code")?.as_str()?, value.get("message")?.as_str()?))
        });
        self.decode_envelope(ok, &data, error)
    }

    pub async fn send_with_retry(&self, request: Request, responses: &[Envelope]) -> Result<String, ServiceError> {
        for (attempt, response) in responses.iter().enumerate() {
            let decoded = self.decode_envelope(response.ok, &response.data, response.error.as_ref().map(|(a,b)| (a.as_str(), b.as_str())));
            if decoded.is_ok() || attempt + 1 == responses.len() { return decoded; }
            let delay_ms = 100_u64.saturating_mul(2_u64.saturating_pow(attempt as u32));
            let _ = (request.method, request.path.as_str(), delay_ms);
        }
        Err(ServiceError::Transport("no response".into()))
    }

    pub fn send(&self, request: &Request) -> Result<String, ServiceError> {
        let url = format!("{}{}", self.base_url, request.path.strip_prefix("/v1").unwrap_or(&request.path));
        let agent = ureq::Agent::new();
        let call = match request.method {
            "GET" => agent.get(&url),
            "POST" => agent.post(&url),
            "PUT" => agent.put(&url),
            method => return Err(ServiceError::Transport(format!("unsupported method {method}"))),
        }.set("Authorization", &request.authorization).set("Content-Type", "application/json");
        let response = match &request.body {
            Some(body) => call.send_string(body),
            None => call.call(),
        };
        let body = match response {
            Ok(response) => response.into_string().map_err(|error| ServiceError::Transport(error.to_string()))?,
            Err(ureq::Error::Status(_, response)) => response.into_string().map_err(|error| ServiceError::Transport(error.to_string()))?,
            Err(error) => return Err(ServiceError::Transport(error.to_string())),
        };
        self.decode_response(&body)
    }
}

pub struct LogisticsService {
    client: InfraiClient,
    threshold: f64,
}

impl LogisticsService {
    pub fn new(client: InfraiClient, threshold: f64) -> Self { Self { client, threshold } }

    pub async fn process(&self, balance: f64, event: ShipmentEvent) -> Result<Vec<Request>, ServiceError> {
        let mut requests = vec![self.client.balance_request()];
        if balance <= self.threshold {
            requests.push(self.client.autorecharge_request(self.threshold, self.threshold * 4.0));
            let recipient = std::env::var("LOW_BALANCE_EMAIL_TO").map_err(|_| ServiceError::Transport("LOW_BALANCE_EMAIL_TO is required for low-balance notifications".into()))?;
            requests.push(self.client.email_request(&recipient, "Shipment balance recharged", "Shipment processing continues."));
        }
        match event {
            ShipmentEvent::Delivered { proof_object, .. } => { let _ = proof_object; }
            ShipmentEvent::Exception { reason, .. } => { let _ = reason; }
            ShipmentEvent::Dispatched { .. } => {}
        }
        Ok(requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_balance_configures_recharge_and_notifies_once() {
        std::env::set_var("LOW_BALANCE_EMAIL_TO", "configured-recipient");
        let client = InfraiClient { key: "test-key".into(), base_url: BASE_URL };
        let service = LogisticsService::new(client, 10.0);
        let requests = super::block_on(service.process(9.5, ShipmentEvent::Exception { shipment_id: "S-7".into(), reason: "address".into() })).unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[1].method, "PUT");
        assert!(requests[1].path.ends_with("/account/autorecharge/configure"));
        assert_eq!(requests[2].method, "POST");
        assert!(requests[2].path.ends_with("/email/send"));
    }

    #[test]
    fn healthy_balance_only_reads_balance() {
        let client = InfraiClient { key: "test-key".into(), base_url: BASE_URL };
        let service = LogisticsService::new(client, 10.0);
        let requests = super::block_on(service.process(10.1, ShipmentEvent::Delivered { shipment_id: "S-8".into(), proof_object: "pod-8".into() })).unwrap();
        assert_eq!(requests.len(), 1);
    }

    #[test]
    fn response_envelope_rejection_is_typed() {
        let client = InfraiClient { key: "test-key".into(), base_url: BASE_URL };
        let error = client.decode_response(r#"{"ok":false,"data":"","error":{"code":"LOW_BALANCE","message":"insufficient funds"}}"#).unwrap_err();
        assert_eq!(error, ServiceError::Infrai { code: "LOW_BALANCE".into(), message: "insufficient funds".into() });
    }

    #[test]
    fn response_envelope_returns_data() {
        let client = InfraiClient { key: "test-key".into(), base_url: BASE_URL };
        assert_eq!(client.decode_response(r#"{"ok":true,"data":{"balance":12.0}}"#).unwrap(), r#"{"balance":12.0}"#);
    }
}

pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker { RawWaker::new(std::ptr::null(), &VTABLE) }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop { if let Poll::Ready(value) = future.as_mut().poll(&mut context) { return value; } }
}
