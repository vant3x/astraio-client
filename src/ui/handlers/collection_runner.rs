use crate::persistence::redact::redact_url;
use crate::services::request_execution::{self, RequestDraft, RunVariables};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::collection_runner::{self, CollectionRunnerState, RequestRunResult};
use futures::SinkExt;
use iced::Task;

pub fn handle_message(app: &mut AstraioApp, msg: collection_runner::Message) -> Task<Message> {
    match msg.clone() {
        collection_runner::Message::StartRun(col_id, col_name, requests) => {
            app.collection_runner_state =
                Some(CollectionRunnerState::new(col_id, col_name, requests));
            app.show_collection_runner = true;

            let runner = match app.collection_runner_state.clone() {
                Some(r) => r,
                None => return Task::none(),
            };
            let collection = app
                .collection_view
                .collections
                .iter()
                .find(|c| c.id == runner.collection_id);
            let variables = RunVariables::new(collection, app.active_environment.as_ref());
            let items = runner
                .requests
                .iter()
                .map(|entry| {
                    RequestDraft::from_saved(
                        entry,
                        &app.global_config.request_config,
                        &app.secret_store,
                    )
                    .map_err(|error| error.to_string())
                })
                .collect();
            let max_response_bytes = app.global_config.max_body_size;

            let run_id = app.http_stream.next_stream_id();
            if let Some(previous) = app.collection_runner_abort.take() {
                previous.abort();
            }
            app.collection_runner_id = Some(run_id);
            let stream = iced::stream::channel(16, move |mut sender| async move {
                run_collection_async(
                    runner,
                    items,
                    variables,
                    max_response_bytes,
                    run_id,
                    &mut sender,
                )
                .await;
                let _ = sender
                    .send(collection_runner::Message::RunCompleted(run_id))
                    .await;
            });
            let (task, abort) = Task::run(stream, Message::CollectionRunnerMsg).abortable();
            app.collection_runner_abort = Some(abort);
            return task;
        }
        collection_runner::Message::RequestCompleted(run_id, result)
            if app.collection_runner_id == Some(run_id) =>
        {
            if let Some(runner) = &mut app.collection_runner_state {
                if result.passed {
                    runner.passed += 1;
                } else {
                    runner.failed += 1;
                }
                runner.results.push(result);
                runner.current_index += 1;
            }
        }
        collection_runner::Message::ToggleStopOnFailure(enabled) => {
            if let Some(runner) = &mut app.collection_runner_state {
                runner.stop_on_failure = enabled;
            }
        }
        collection_runner::Message::DelayChanged(delay) => {
            if let Some(runner) = &mut app.collection_runner_state {
                runner.delay_ms = delay;
            }
        }
        collection_runner::Message::Stop => {
            app.collection_runner_id = None;
            if let Some(abort) = app.collection_runner_abort.take() {
                abort.abort();
            }
            if let Some(runner) = &mut app.collection_runner_state {
                runner.is_cancelled = true;
                runner.is_running = false;
            }
        }
        collection_runner::Message::Close => {
            app.collection_runner_id = None;
            if let Some(abort) = app.collection_runner_abort.take() {
                abort.abort();
            }
            app.show_collection_runner = false;
            app.collection_runner_state = None;
        }
        collection_runner::Message::RunCompleted(run_id)
            if app.collection_runner_id == Some(run_id) =>
        {
            app.collection_runner_id = None;
            app.collection_runner_abort = None;
            if let Some(runner) = &mut app.collection_runner_state {
                runner.is_running = false;
            }
        }
        collection_runner::Message::RunCompleted(_)
        | collection_runner::Message::RequestCompleted(_, _) => {}
    }
    Task::none()
}

async fn run_collection_async(
    runner: CollectionRunnerState,
    drafts: Vec<Result<RequestDraft, String>>,
    mut variables: RunVariables,
    max_response_bytes: usize,
    run_id: u64,
    sender: &mut futures::channel::mpsc::Sender<collection_runner::Message>,
) {
    let mut clients = Default::default();
    let cookies = Default::default();
    let delay = std::time::Duration::from_millis(runner.delay_ms.parse().unwrap_or(0));
    for (index, (entry, draft)) in runner.requests.iter().zip(drafts).enumerate() {
        if runner.is_cancelled {
            break;
        }
        let start = std::time::Instant::now();
        let (status_code, passed, error) = match draft.and_then(|draft| {
            draft
                .prepare(&variables)
                .map(|request| (request, draft.scripts))
                .map_err(|error| error.to_string())
        }) {
            Ok((request, scripts)) => match request_execution::execute_saved(
                request,
                scripts,
                &mut variables,
                &mut clients,
                &cookies,
                max_response_bytes,
            )
            .await
            {
                Ok(result) => (
                    Some(result.response.status),
                    (200..300).contains(&result.response.status) && result.error.is_none(),
                    result.error,
                ),
                Err(error) => (None, false, Some(error.to_string())),
            },
            Err(error) => (None, false, Some(error)),
        };
        let result = RequestRunResult {
            request_id: entry.id,
            name: entry.name.clone(),
            method: entry.method.clone(),
            url: redact_url(&entry.url),
            status_code,
            duration_ms: start.elapsed().as_millis() as u64,
            passed,
            error,
        };
        if sender
            .send(collection_runner::Message::RequestCompleted(run_id, result))
            .await
            .is_err()
            || (runner.stop_on_failure && !passed)
        {
            return;
        }
        if !delay.is_zero() && index + 1 < runner.requests.len() {
            tokio::time::sleep(delay).await;
        }
    }
}
