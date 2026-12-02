pub mod gemini;

#[derive(Debug, Clone)]
pub struct Turn {
    /// "user" oppure "model".
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub prompt_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Debug, Clone)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub input_token_limit: i64,
}
