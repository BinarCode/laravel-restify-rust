
/// The application with its MCP server in `mode`, and read-only or not, as PHP's server answered.
fn mcp_app(mode: McpMode, read_only: bool) -> Application {
    configure()
        .with_config(move |config, _| {
            let restify = config.section_mut::<RestifyConfig>();
            restify.mcp_mode = mode;
            restify.mcp_read_only = read_only;
        })
        .create()
}

/// Replays the steps of a cassette that PHP's MCP server at `recorded_at` answered, against this
/// application's MCP server, and compares them as an MCP client sees them.
async fn replay_mcp_cassette(
    app: &Application,
    name: &str,
    recorded_at: &str,
    except: &[(&str, &str, &str)],
) -> laravel::Result<()> {
{fake_call}    let cassette = prepare(name).await?;
    let divergences = divergences(name, except)?;
    restify::testing::replay_mcp(app, &cassette, recorded_at, {served_at}, &divergences).await;

    Ok(())
}

/// A test that replays the steps of `restify-oracle/cassettes/<file>.json` that PHP's MCP server at
/// `$path` answered, against this application in that server's mode. A Rust application serves one
/// MCP server, in one mode, so each PHP server's steps get an application of their own.
macro_rules! mcp_cassette {
    (
        $name:ident, $file:literal, $path:literal, $mode:expr, $read_only:expr
        $(, [$(($step:literal, $pointer:literal, $reason:literal $(,)?)),* $(,)?])? $(,)?
    ) => {
        mod $name {
            use super::*;

            fn app() -> Application {
                mcp_app($mode, $read_only)
            }

            #[laravel::test(app = app)]
            async fn replay(app: Application) -> laravel::Result<()> {
                replay_mcp_cassette(&app, $file, $path, &[$($(($step, $pointer, $reason)),*)?]).await
            }
        }
    };
}
