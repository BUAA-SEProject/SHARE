#[tokio::main]
async fn main() -> std::process::ExitCode {
    match share_mod_etl::batch_disambiguate(std::env::args().skip(1)).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("自动治理未全部完成，{}", error.to_response("").message);
            std::process::ExitCode::FAILURE
        }
    }
}
