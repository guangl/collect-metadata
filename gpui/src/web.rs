use serde_json::Value;

#[derive(Clone)]
pub struct Backend;

impl Backend {
    pub async fn bytes(&self, path: String, body: Option<Value>) -> Result<Vec<u8>, String> {
        use gloo_net::http::Request;
        let request = match body {
            Some(v) => Request::post(&path).json(&v).map_err(|e| e.to_string())?,
            None => Request::get(&path).build().map_err(|e| e.to_string())?,
        };
        let res = request.send().await.map_err(|e| e.to_string())?;
        let status = res.status();
        let data = res.binary().await.map_err(|e| e.to_string())?;
        if !(200..300).contains(&status) {
            return Err(super::response_error(status, &data));
        }
        Ok(data)
    }
}

#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export function downloadJson(text) {
    const url = URL.createObjectURL(new Blob([text], {type: 'application/json;charset=utf-8'}));
    const link = document.createElement('a');
    link.href = url; link.download = 'metadata.json'; link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}
"#)]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=downloadJson)]
    pub fn download_json(text: &str);
}

impl Backend {
    pub fn theme(&self, choice: Option<u8>) -> u8 {
        let store = web_sys::window().and_then(|w| w.local_storage().ok().flatten());
        if let Some(value) = choice {
            if let Some(store) = store {
                let _ = store.set_item(
                    "collect-metadata-theme",
                    ["system", "light", "dark"][value as usize],
                );
            }
            return value;
        }
        match store
            .and_then(|s| s.get_item("collect-metadata-theme").ok().flatten())
            .as_deref()
        {
            Some("light") => 1,
            Some("dark") => 2,
            _ => 0,
        }
    }
}
