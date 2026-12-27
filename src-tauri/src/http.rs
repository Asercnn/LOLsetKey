use reqwest::blocking::{Client, Response};
use reqwest::Method;
use serde_json::Value;
use std::time::Duration;

pub trait Api {
    fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Vec<u8>, String>;

    fn get(&self, path: &str) -> Result<Value, String> {
        let bytes = self.request(Method::GET, path, None)?;
        serde_json::from_slice(&bytes).map_err(|_| format!("{path} 未返回有效 JSON"))
    }
}

pub struct Lcu {
    client: Client,
    port: u16,
    token: String,
}

impl Lcu {
    pub fn new(port: u16, token: String) -> Result<Self, String> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            // The desktop client uses a self-signed certificate. Only allow loopback.
            .danger_accept_invalid_certs(true)
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| "无法初始化本地连接")?;
        Ok(Self {
            client,
            port,
            token,
        })
    }

    fn send(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Response, String> {
        let mut req = self
            .client
            .request(method, format!("https://127.0.0.1:{}{}", self.port, path))
            .basic_auth("riot", Some(&self.token));
        if let Some(data) = body {
            req = req
                .header("Content-Type", "application/json")
                .body(data.to_string());
        }
        let response = req
            .send()
            .map_err(|_| format!("客户端连接失败或超时：{path}"))?;
        if !response.status().is_success() {
            return Err(format!("{path} 返回 HTTP {}", response.status()));
        }
        Ok(response)
    }
}

impl Api for Lcu {
    fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Vec<u8>, String> {
        self.send(method, path, body)?
            .bytes()
            .map(|b| b.to_vec())
            .map_err(|_| "客户端响应读取失败".into())
    }
}
