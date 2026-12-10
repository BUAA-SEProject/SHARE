use share_storage::AppConfig;

pub const BASE: &str = "https://public.example.test/share";
pub const FROM: &str = "sender@example.test";

pub fn config(port: u16) -> AppConfig {
    AppConfig {
        app_env: "test".into(),
        api_host: String::new(),
        api_port: 0,
        app_secret: "isolated-test-key".into(),
        public_base_url: Some(format!("{BASE}/")),
        trust_proxy_headers: false,
        database_url: String::new(),
        opensearch_url: String::new(),
        opensearch_works_index: String::new(),
        opensearch_scholars_index: String::new(),
        s3_endpoint: None,
        s3_region: String::new(),
        s3_access_key: None,
        s3_secret_key: None,
        s3_bucket_raw_sources: String::new(),
        s3_bucket_claim_proofs: String::new(),
        smtp_host: Some("127.0.0.1".into()),
        smtp_port: Some(port),
        smtp_from: Some(FROM.into()),
        smtp_tls_enabled: false,
        smtp_password: None,
        smtp_secret_configured: false,
        orcid_client_id: None,
        orcid_client_secret: None,
        orcid_configured: false,
        orcid_redirect_uri: None,
        orcid_env: None,
        openalex_api_key: None,
        openalex_configured: false,
        maintenance_mode: false,
    }
}
