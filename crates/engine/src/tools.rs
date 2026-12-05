use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::agent_tools::AgentTool;
use crate::attachments::Attachment;
use crate::engine::{
    ChatInfo, Composer, Config, Delivery, Dialog, Engine, JobRequest, Question, Reply, Status,
};
use crate::models::Model;
use crate::repo;
use crate::transcript::{LATEST, Message, Part, Role, Window};
use crate::turns::Counts;

const DEFAULT_CHATS: usize = 50;
const MAX_CHATS: usize = 500;
const DEFAULT_GROUP_CHATS: usize = 5;
const MAX_MESSAGES: usize = 500;
const MAX_IMAGES: usize = 8;
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    ListChats,
    ListChatGroups,
    ListProjects,
    ChatView,
    ToolOutput,
    BackgroundJob,
    ChatImage,
    SendMessage,
    EditQueuedMessage,
    DeleteQueuedMessage,
    SteerQueuedMessage,
    ResumeQueue,
    CreateChat,
    InterruptChat,
    TakeOverChat,
    RespondToInput,
    RenameChat,
    MoveChat,
    DeleteChat,
    TurnChanges,
    ChatDetails,
    ChatChanges,
    ListModels,
    SetChatModel,
    ComposerInfo,
    ListSkills,
    PolishDictation,
    GetSettings,
    SetSettings,
    AgentToolStatus,
    SetUpAgentTool,
    SetWebAccess,
    CheckAgentToolUpdate,
    UpdateAgentTool,
    ListResources,
    SetResource,
    InstallPackage,
    RemovePackage,
    GetInstructions,
    SaveInstructions,
    LinkInstructions,
    ListMcpServers,
    AddMcpServer,
    SetMcpServer,
    McpSignIn,
    McpSignOut,
    ListAccounts,
    AccountQuota,
    SignIn,
    SignInState,
    AnswerSignIn,
    CancelSignIn,
    SignOut,
    GetPhoneLink,
    LinkPhone,
    StopLinkingPhone,
    UnlinkPhone,
}

impl Tool {
    /// Phone calls must not change this Mac's or pi's settings, or redirect its relay.
    /// The phone doesn't show tool output, so the relay never carries it.
    pub fn for_phone(self) -> bool {
        !matches!(
            self,
            Self::ToolOutput
                | Self::BackgroundJob
                | Self::SetSettings
                | Self::AgentToolStatus
                | Self::SetUpAgentTool
                | Self::SetWebAccess
                | Self::CheckAgentToolUpdate
                | Self::UpdateAgentTool
                | Self::ListResources
                | Self::SetResource
                | Self::InstallPackage
                | Self::RemovePackage
                | Self::GetInstructions
                | Self::SaveInstructions
                | Self::LinkInstructions
                | Self::ListMcpServers
                | Self::AddMcpServer
                | Self::SetMcpServer
                | Self::McpSignIn
                | Self::McpSignOut
                | Self::ListAccounts
                | Self::AccountQuota
                | Self::SignIn
                | Self::SignInState
                | Self::AnswerSignIn
                | Self::CancelSignIn
                | Self::SignOut
                | Self::GetPhoneLink
                | Self::LinkPhone
                | Self::StopLinkingPhone
                | Self::UnlinkPhone
        )
    }
}

impl FromStr for Tool {
    type Err = anyhow::Error;

    fn from_str(name: &str) -> Result<Self> {
        Ok(match name {
            "list_chats" => Self::ListChats,
            "list_chat_groups" => Self::ListChatGroups,
            "list_projects" => Self::ListProjects,
            "chat_view" => Self::ChatView,
            "tool_output" => Self::ToolOutput,
            "background_job" => Self::BackgroundJob,
            "chat_image" => Self::ChatImage,
            "send_message" => Self::SendMessage,
            "edit_queued_message" => Self::EditQueuedMessage,
            "delete_queued_message" => Self::DeleteQueuedMessage,
            "steer_queued_message" => Self::SteerQueuedMessage,
            "resume_queue" => Self::ResumeQueue,
            "create_chat" => Self::CreateChat,
            "interrupt_chat" => Self::InterruptChat,
            "take_over_chat" => Self::TakeOverChat,
            "respond_to_input" => Self::RespondToInput,
            "rename_chat" => Self::RenameChat,
            "move_chat" => Self::MoveChat,
            "delete_chat" => Self::DeleteChat,
            "turn_changes" => Self::TurnChanges,
            "chat_details" => Self::ChatDetails,
            "chat_changes" => Self::ChatChanges,
            "list_models" => Self::ListModels,
            "set_chat_model" => Self::SetChatModel,
            "composer_info" => Self::ComposerInfo,
            "list_skills" => Self::ListSkills,
            "polish_dictation" => Self::PolishDictation,
            "get_settings" => Self::GetSettings,
            "set_settings" => Self::SetSettings,
            "agent_tool_status" => Self::AgentToolStatus,
            "set_up_agent_tool" => Self::SetUpAgentTool,
            "set_web_access" => Self::SetWebAccess,
            "check_agent_tool_update" => Self::CheckAgentToolUpdate,
            "update_agent_tool" => Self::UpdateAgentTool,
            "list_resources" => Self::ListResources,
            "set_resource" => Self::SetResource,
            "install_package" => Self::InstallPackage,
            "remove_package" => Self::RemovePackage,
            "get_instructions" => Self::GetInstructions,
            "save_instructions" => Self::SaveInstructions,
            "link_instructions" => Self::LinkInstructions,
            "list_mcp_servers" => Self::ListMcpServers,
            "add_mcp_server" => Self::AddMcpServer,
            "set_mcp_server" => Self::SetMcpServer,
            "mcp_sign_in" => Self::McpSignIn,
            "mcp_sign_out" => Self::McpSignOut,
            "list_accounts" => Self::ListAccounts,
            "account_quota" => Self::AccountQuota,
            "sign_in" => Self::SignIn,
            "sign_in_state" => Self::SignInState,
            "answer_sign_in" => Self::AnswerSignIn,
            "cancel_sign_in" => Self::CancelSignIn,
            "sign_out" => Self::SignOut,
            "get_phone_link" => Self::GetPhoneLink,
            "link_phone" => Self::LinkPhone,
            "stop_linking_phone" => Self::StopLinkingPhone,
            "unlink_phone" => Self::UnlinkPhone,
            _ => bail!("no tool {name}"),
        })
    }
}

pub async fn call(engine: &Engine, tool: Tool, args: Value) -> Result<Value> {
    match tool {
        Tool::ListChats => list_chats(engine, parse(args)?),
        Tool::ListChatGroups => list_chat_groups(engine, parse(args)?),
        Tool::ListProjects => Ok(list_projects(engine)),
        Tool::ChatView => chat_view(engine, parse(args)?).await,
        Tool::ToolOutput => {
            let args: ToolArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.tool_output(&args.chat, &args.call).await?,
            )?)
        }
        Tool::BackgroundJob => {
            #[derive(Deserialize)]
            struct Args {
                chat: String,
                request: JobRequest,
            }
            let Args { chat, request } = parse(args)?;
            engine.background_job(&chat, request)
        }
        Tool::ChatImage => {
            let args: ImageArgs = parse(args)?;
            let image = engine.image(&args.chat, &args.message, args.index).await?;
            Ok(serde_json::to_value(image)?)
        }
        Tool::SendMessage => send_message(engine, parse(args)?).await,
        Tool::EditQueuedMessage => {
            let args: QueueArgs = parse(args)?;
            engine
                .edit_queued(
                    &args.chat,
                    &args.id,
                    args.text.as_deref().context("text is required")?,
                )
                .await?;
            Ok(json!({}))
        }
        Tool::DeleteQueuedMessage => {
            let args: QueueArgs = parse(args)?;
            engine.delete_queued(&args.chat, &args.id).await?;
            Ok(json!({}))
        }
        Tool::SteerQueuedMessage => {
            let args: QueueArgs = parse(args)?;
            engine.steer_queued(&args.chat, &args.id).await?;
            Ok(json!({}))
        }
        Tool::ResumeQueue => {
            let args: ChatArgs = parse(args)?;
            engine.resume_queue(&args.chat).await?;
            Ok(json!({}))
        }
        Tool::CreateChat => create_chat(engine, parse(args)?).await,
        Tool::InterruptChat => interrupt_chat(engine, parse(args)?).await,
        Tool::TakeOverChat => take_over_chat(engine, parse(args)?).await,
        Tool::RespondToInput => respond_to_input(engine, parse(args)?).await,
        Tool::RenameChat => rename_chat(engine, parse(args)?).await,
        Tool::MoveChat => move_chat(engine, parse(args)?).await,
        Tool::DeleteChat => delete_chat(engine, parse(args)?).await,
        Tool::TurnChanges => turn_changes(engine, parse(args)?).await,
        Tool::ChatDetails => {
            let args: ChatArgs = parse(args)?;
            let (session, changes, composer) = tokio::join!(
                engine.details(&args.chat),
                engine.chat_counts(&args.chat),
                engine.composer(&args.chat)
            );
            let (details, spent, quota) = session?;
            let composer = composer?;
            let (changes, error) = match changes {
                Ok(counts) => (
                    Some(
                        json!({"files": counts.files, "additions": counts.additions, "deletions": counts.deletions}),
                    ),
                    None,
                ),
                Err(error) => (None, Some(format!("{error:#}"))),
            };
            Ok(
                json!({"compactions": details.compactions, "pullRequests": details.pull_requests, "spent": spent, "contextUsage": settings(&composer)["contextUsage"], "quota": quota, "changes": changes, "changesError": error}),
            )
        }
        Tool::ChatChanges => {
            let args: ChatArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.chat_changes(&args.chat).await?,
            )?)
        }
        Tool::ListModels => list_models(engine).await,
        Tool::SetChatModel => set_chat_model(engine, parse(args)?).await,
        Tool::ComposerInfo => composer_info(engine, parse(args)?).await,
        Tool::ListSkills => list_skills(engine, parse(args)?).await,
        Tool::PolishDictation => polish_dictation(engine, parse(args)?).await,
        Tool::GetSettings => Ok(serde_json::to_value(engine.settings())?),
        Tool::SetSettings => Ok(serde_json::to_value(
            engine.set_settings(parse(args)?).await?,
        )?),
        // Piron sets up Cua Driver on macOS only.
        #[cfg(target_os = "macos")]
        Tool::AgentToolStatus => {
            let ctx = engine.agent_tool_context();
            let (web, browser, computer) = tokio::join!(
                AgentTool::Web.status(&ctx),
                AgentTool::Browser.status(&ctx),
                AgentTool::Computer.status(&ctx),
            );
            Ok(json!({"web": web?, "browser": browser?, "computer": computer?}))
        }
        #[cfg(not(target_os = "macos"))]
        Tool::AgentToolStatus => {
            let ctx = engine.agent_tool_context();
            let (web, browser) =
                tokio::join!(AgentTool::Web.status(&ctx), AgentTool::Browser.status(&ctx));
            Ok(json!({"web": web?, "browser": browser?}))
        }
        Tool::SetUpAgentTool => {
            let args: AgentToolArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.set_up_agent_tool(args.tool).await,
            )?)
        }
        Tool::SetWebAccess => {
            let args: SetWebAccessArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.set_web_access(args.enabled).await?,
            )?)
        }
        Tool::CheckAgentToolUpdate => {
            let args: CheckAgentToolUpdateArgs = parse(args)?;
            let ctx = engine.agent_tool_context();
            Ok(serde_json::to_value(
                args.tool.check_update(&ctx, args.force).await,
            )?)
        }
        Tool::UpdateAgentTool => {
            let args: AgentToolArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.update_agent_tool(args.tool).await,
            )?)
        }
        Tool::ListResources => engine.resources(None).await,
        Tool::SetResource => engine.resources(Some(&parse(args)?)).await,
        Tool::InstallPackage => {
            let args: PackageArgs = parse(args)?;
            engine.install_package(&args.source).await
        }
        Tool::RemovePackage => {
            let args: PackageArgs = parse(args)?;
            engine.remove_package(&args.source).await
        }
        Tool::GetInstructions => Ok(serde_json::to_value(engine.instructions().await?)?),
        Tool::SaveInstructions => {
            let args: SaveInstructionsArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine
                    .save_instructions(args.content, args.expected)
                    .await?,
            )?)
        }
        Tool::LinkInstructions => {
            let args: LinkInstructionsArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.link_instructions(args.agent).await?,
            )?)
        }
        Tool::ListMcpServers => Ok(serde_json::to_value(engine.mcp_servers().await?)?),
        Tool::AddMcpServer => Ok(serde_json::to_value(
            engine.add_mcp_server(parse(args)?).await?,
        )?),
        Tool::SetMcpServer => {
            let args: SetMcpArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.set_mcp_server(&args.server, args.enabled).await?,
            )?)
        }
        Tool::McpSignIn => {
            let args: McpSignInArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.start_mcp_sign_in(&args.server, args.reauth)?,
            )?)
        }
        Tool::McpSignOut => {
            let args: McpServerArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.mcp_sign_out(&args.server).await?,
            )?)
        }
        Tool::ListAccounts => engine.accounts().await,
        Tool::AccountQuota => engine.account_quota().await,
        Tool::SignIn => {
            let args: SignInArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine.start_sign_in(&args.provider, args.api_key)?,
            )?)
        }
        Tool::SignInState => {
            let args: SignInTargetArgs = parse(args)?;
            Ok(serde_json::to_value(engine.sign_in(args.target).state())?)
        }
        Tool::AnswerSignIn => {
            let args: AnswerArgs = parse(args)?;
            Ok(serde_json::to_value(
                engine
                    .sign_in(args.target)
                    .answer(&args.prompt, &args.value)
                    .await?,
            )?)
        }
        Tool::CancelSignIn => {
            let args: AttemptArgs = parse(args)?;
            let sign_in = engine.sign_in(args.target);
            sign_in.cancel(args.attempt);
            Ok(serde_json::to_value(sign_in.state())?)
        }
        Tool::SignOut => {
            let args: ProviderArgs = parse(args)?;
            engine.sign_out(&args.provider).await
        }
        Tool::GetPhoneLink => Ok(phone_link(engine)),
        Tool::LinkPhone => {
            let args: LinkArgs = parse(args)?;
            engine.link_phone(args.relay.as_deref())?;
            Ok(phone_link(engine))
        }
        Tool::StopLinkingPhone => {
            engine.stop_pairing();
            Ok(phone_link(engine))
        }
        Tool::UnlinkPhone => {
            let args: UnlinkArgs = parse(args)?;
            engine.unlink_phone(&args.phone)?;
            Ok(phone_link(engine))
        }
    }
}

fn parse<T: DeserializeOwned>(args: Value) -> Result<T> {
    let args = if args.is_null() { json!({}) } else { args };
    serde_json::from_value(args).context("invalid arguments")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentToolArgs {
    tool: AgentTool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetWebAccessArgs {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckAgentToolUpdateArgs {
    tool: AgentTool,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SignInArgs {
    provider: String,
    #[serde(default)]
    api_key: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignInTargetArgs {
    #[serde(default)]
    target: crate::sign_in::Target,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerArgs {
    #[serde(default)]
    target: crate::sign_in::Target,
    prompt: String,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptArgs {
    #[serde(default)]
    target: crate::sign_in::Target,
    attempt: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderArgs {
    provider: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageArgs {
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveInstructionsArgs {
    content: String,
    /// What the user started editing; None when there was no file.
    expected: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkInstructionsArgs {
    agent: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetMcpArgs {
    server: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpSignInArgs {
    server: String,
    #[serde(default)]
    reauth: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpServerArgs {
    server: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkArgs {
    relay: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnlinkArgs {
    phone: String,
}

fn phone_link(engine: &Engine) -> Value {
    json!({"link": engine.phone(), "phones": engine.linked_phones(), "pairing": engine.pairing(), "relay": engine.relay()})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListChatsArgs {
    limit: Option<usize>,
}

fn list_chats(engine: &Engine, args: ListChatsArgs) -> Result<Value> {
    let chats = engine.chats();
    let limit = args.limit.unwrap_or(DEFAULT_CHATS).clamp(1, MAX_CHATS);
    let summaries: Vec<Value> = chats
        .iter()
        .take(limit)
        .map(|chat| summary(chat, engine.config()))
        .collect();
    Ok(json!({"total": chats.len(), "chats": summaries}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListChatGroupsArgs {
    limit: Option<usize>,
    #[serde(default)]
    more: Vec<GroupLimit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupLimit {
    project: Option<PathBuf>,
    limit: usize,
}

fn list_chat_groups(engine: &Engine, args: ListChatGroupsArgs) -> Result<Value> {
    let config = engine.config();
    let default = args
        .limit
        .unwrap_or(DEFAULT_GROUP_CHATS)
        .clamp(1, MAX_CHATS);
    let mut groups: Vec<(Option<PathBuf>, Vec<ChatInfo>)> = Vec::new();
    let mut positions: HashMap<Option<PathBuf>, usize> = HashMap::new();
    for chat in engine.chats() {
        let project = config.is_project(&chat.cwd).then(|| chat.cwd.clone());
        let at = *positions.entry(project.clone()).or_insert_with(|| {
            groups.push((project, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(chat);
    }
    let groups: Vec<Value> = groups
        .iter()
        .map(|(project, chats)| {
            let more = args.more.iter().find(|more| more.project == *project);
            let limit = more.map_or(default, |more| more.limit.clamp(1, MAX_CHATS));
            let page: Vec<Value> = chats
                .iter()
                .take(limit)
                .map(|chat| summary(chat, config))
                .collect();
            json!({
                "project": project.as_deref().map(self::project),
                "total": chats.len(),
                "chats": page,
            })
        })
        .collect();
    Ok(json!({"groups": groups}))
}

fn list_projects(engine: &Engine) -> Value {
    let mut folders: Vec<PathBuf> = engine
        .chats()
        .into_iter()
        .map(|chat| chat.cwd)
        .filter(|cwd| engine.config().is_project(cwd))
        .collect();
    folders.sort();
    folders.dedup();
    let projects: Vec<Value> = folders
        .iter()
        .map(|path| {
            let mut project = project(path);
            project["git"] = json!(path.join(".git").exists());
            project
        })
        .collect();
    json!({"projects": projects})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewArgs {
    chat: String,
    limit: Option<usize>,
    /// The message to show from, to the end: the first one shown, so the
    /// page keeps it as new messages come.
    from: Option<String>,
    #[serde(default)]
    earlier: usize,
    /// Include the model's thinking, often most of a page's bytes, which
    /// the phone doesn't show.
    #[serde(default)]
    thinking: bool,
    known: Option<String>,
}

/// Return null `read` when the caller already has this version.
async fn chat_view(engine: &Engine, args: ViewArgs) -> Result<Value> {
    let window = match args.from {
        Some(id) => Window::From {
            id,
            earlier: args.earlier.min(MAX_MESSAGES),
        },
        None => Window::Latest(args.limit.unwrap_or(LATEST).clamp(1, MAX_MESSAGES)),
    };
    let shape = match &window {
        Window::Latest(n) => format!("latest {n}"),
        Window::From { id, earlier } => format!("from {id} {earlier}"),
    };
    let mut view = engine.view(&args.chat, window).await?;
    if !args.thinking {
        for message in &mut view.page.messages {
            message
                .parts
                .retain(|part| !matches!(part, Part::Thinking { .. }));
        }
    }
    let version = format!(
        "{}|{}|{}|{shape}",
        view.page.leaf.as_deref().unwrap_or_default(),
        view.revision,
        label(view.chat.status),
    );
    let read = if args.known.as_deref() == Some(version.as_str()) {
        None
    } else {
        let runs = match engine.run_counts(&args.chat).await {
            Ok(runs) => turn_changes_of(&view.page.messages, &runs, view.latest_turn),
            Err(e) => {
                eprintln!("reading chat {}'s run changes: {e:#}", args.chat);
                Vec::new()
            }
        };
        Some(json!({
            "total": view.page.total,
            "olderRemaining": view.page.older(),
            "pendingInput": view.question.as_ref().map(pending_input),
            "run": view.run,
            "failure": view.failure,
            "queued": view.queued,
            "messages": view.page.messages,
            "turnChanges": runs,
        }))
    };
    Ok(json!({
        "chat": summary(&view.chat, engine.config()),
        "version": version,
        "read": read,
    }))
}

/// Attach a run's diff to its last assistant reply; steering prompts stay in that run.
pub(crate) fn turn_changes_of(
    messages: &[Message],
    runs: &BTreeMap<i64, Counts>,
    latest_turn: Option<i64>,
) -> Vec<Value> {
    let starts = |m: &Message| {
        m.role == Role::User
            && (runs.contains_key(&m.created_at) || latest_turn == Some(m.created_at))
    };
    let mut out = Vec::new();
    for (i, message) in messages.iter().enumerate() {
        let Some(counts) = runs.get(&message.created_at).filter(|_| starts(message)) else {
            continue;
        };
        if counts.files == 0 {
            continue;
        }
        let end = messages[i + 1..]
            .iter()
            .position(starts)
            .map_or(messages.len(), |n| i + 1 + n);
        let Some(reply) = messages[i..end]
            .iter()
            .rfind(|message| message.role == Role::Assistant)
        else {
            continue;
        };
        out.push(json!({
            "turn": message.created_at.to_string(),
            "after": reply.id,
            "files": counts.files,
            "additions": counts.additions,
            "deletions": counts.deletions,
        }));
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolArgs {
    chat: String,
    call: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageArgs {
    chat: String,
    message: String,
    index: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TurnArgs {
    chat: String,
    turn: String,
}

async fn turn_changes(engine: &Engine, args: TurnArgs) -> Result<Value> {
    find(engine, &args.chat)?;
    let key = args
        .turn
        .parse()
        .with_context(|| format!("no run {}", args.turn))?;
    match engine.run_changes(&args.chat, key).await? {
        Some(diff) => Ok(json!(diff)),
        None => bail!("this run's changes weren't kept"),
    }
}

async fn list_models(engine: &Engine) -> Result<Value> {
    let available = engine.models().await?;
    let picked = engine.settings().chat_models;
    let models: Vec<Value> = available
        .models
        .iter()
        .map(|m| {
            let mut out = model(m);
            if !picked.is_empty() && !picked.contains(&m.id) {
                out["hidden"] = json!(true);
            }
            out
        })
        .collect();
    Ok(
        json!({"models": models, "default": available.default, "defaultReasoning": available.reasoning}),
    )
}

fn model(model: &Model) -> Value {
    json!({"id": model.id, "label": model.name, "reasoningLevels": model.levels})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetModelArgs {
    chat: String,
    model: Option<String>,
    reasoning: Option<String>,
}

async fn set_chat_model(engine: &Engine, args: SetModelArgs) -> Result<Value> {
    find(engine, &args.chat)?;
    let (model, reasoning) = (args.model.as_deref(), args.reasoning.as_deref());
    let composer = engine.set_model(&args.chat, model, reasoning).await?;
    Ok(settings(&composer))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComposerInfoArgs {
    chat: Option<String>,
    project: Option<PathBuf>,
}

async fn composer_info(engine: &Engine, args: ComposerInfoArgs) -> Result<Value> {
    let (cwd, composer) = match &args.chat {
        Some(id) => {
            let chat = find(engine, id)?;
            (Some(chat.cwd), Some(engine.composer(id).await?))
        }
        None => (args.project, None),
    };
    let checkout = match &cwd {
        Some(cwd) => repo::checkout(cwd).await,
        None => None,
    };
    let mut answer = composer.as_ref().map_or_else(|| json!({}), settings);
    answer["checkout"] = json!(checkout.as_ref().map(|checkout| {
        if checkout.worktree {
            "worktree"
        } else {
            "local"
        }
    }));
    answer["branch"] = json!(checkout.and_then(|checkout| checkout.branch));
    Ok(answer)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListSkillsArgs {
    chat: Option<String>,
    project: Option<PathBuf>,
}

async fn list_skills(engine: &Engine, args: ListSkillsArgs) -> Result<Value> {
    let skills = match &args.chat {
        Some(id) => engine.skills(id).await?,
        None => engine.skills_in(args.project.as_deref()).await?,
    };
    let skills: Vec<Value> = skills
        .iter()
        .map(|skill| {
            json!({"name": skill.name, "description": skill.description, "ref": skill.reference(), "path": skill.path})
        })
        .collect();
    Ok(json!({"skills": skills}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolishArgs {
    text: String,
}

async fn polish_dictation(engine: &Engine, args: PolishArgs) -> Result<Value> {
    Ok(json!({"text": engine.polish(&args.text).await?}))
}

fn settings(composer: &Composer) -> Value {
    json!({
        "model": composer.model,
        "reasoning": composer.thinking,
        "contextUsage": {
            "tokens": composer.context_tokens,
            "window": composer.context_window,
        },
        "spent": composer.spent,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QueueArgs {
    chat: String,
    id: String,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendArgs {
    chat: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    images: Vec<Attachment>,
}

async fn send_message(engine: &Engine, args: SendArgs) -> Result<Value> {
    let text = args.text.trim();
    let images = checked(args.images)?;
    if text.is_empty() && images.is_empty() {
        bail!("the message is empty");
    }
    find(engine, &args.chat)?;
    let (delivery, text) = engine.send(&args.chat, text, images).await?;
    Ok(json!({"chatId": args.chat, "delivery": delivery_name(delivery), "text": text}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateChatArgs {
    project: Option<PathBuf>,
    prompt: Option<String>,
    #[serde(default)]
    images: Vec<Attachment>,
    model: Option<String>,
    reasoning: Option<String>,
}

/// Return sendError after partial creation; retrying the whole call would duplicate the chat.
async fn create_chat(engine: &Engine, args: CreateChatArgs) -> Result<Value> {
    let images = checked(args.images)?;
    let cwd = match &args.project {
        Some(project) => project.clone(),
        None => {
            let day = chrono::Local::now().format("%Y-%m-%d");
            let tag = &uuid::Uuid::new_v4().simple().to_string()[..8];
            let cwd = engine.config().scratch_dir().join(format!("{day}-{tag}"));
            std::fs::create_dir_all(&cwd).with_context(|| format!("creating {}", cwd.display()))?;
            cwd
        }
    };
    let id = engine.create(&cwd).await?;
    let mut answer = json!({
        "chatId": id,
        "project": args.project.as_deref().map(project),
        "text": args.prompt.as_deref().map_or("", str::trim),
    });
    if args.model.is_some() || args.reasoning.is_some() {
        let (model, reasoning) = (args.model.as_deref(), args.reasoning.as_deref());
        if let Err(e) = engine.set_model(&id, model, reasoning).await {
            answer["sendError"] = json!(format!("setting the model: {e:#}"));
            return Ok(answer);
        }
    }
    let prompt = args.prompt.as_deref().map_or("", str::trim);
    if !prompt.is_empty() || !images.is_empty() {
        match engine.send(&id, prompt, images).await {
            Ok((delivery, text)) => {
                answer["delivery"] = json!(delivery_name(delivery));
                answer["text"] = json!(text);
            }
            Err(e) => answer["sendError"] = json!(format!("{e:#}")),
        }
    }
    Ok(answer)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatArgs {
    chat: String,
}

async fn interrupt_chat(engine: &Engine, args: ChatArgs) -> Result<Value> {
    find(engine, &args.chat)?;
    engine.interrupt(&args.chat).await?;
    Ok(json!({"chatId": args.chat}))
}

pub(crate) fn pending_input(question: &Question) -> Value {
    let dialog = match question.dialog {
        Dialog::Select => "select",
        Dialog::Confirm => "confirm",
        Dialog::Input => "input",
        Dialog::Editor => "editor",
    };
    json!({
        "id": question.id,
        "dialog": dialog,
        "title": question.title,
        "message": question.message,
        "options": question.options,
        "prefill": question.prefill,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RespondArgs {
    chat: String,
    /// The dialog's `id`, so an answer can't land on a newer one.
    id: String,
    value: Option<String>,
    confirmed: Option<bool>,
}

async fn respond_to_input(engine: &Engine, args: RespondArgs) -> Result<Value> {
    let question = engine
        .question(&args.chat)
        .filter(|q| q.id == args.id)
        .context("this chat has no such open question")?;
    let reply = match (question.dialog, args.value, args.confirmed) {
        (Dialog::Confirm, None, Some(yes)) => Reply::Confirmed(yes),
        (Dialog::Confirm, ..) => bail!("a confirm takes `confirmed`"),
        (Dialog::Select, Some(value), None) if question.options.contains(&value) => {
            Reply::Value(value)
        }
        (Dialog::Select, ..) => bail!("pick one of the options"),
        (Dialog::Input | Dialog::Editor, Some(value), None) => Reply::Value(value),
        (Dialog::Input | Dialog::Editor, ..) => bail!("this dialog takes a `value`"),
    };
    engine.respond(&args.chat, &question.id, reply).await?;
    Ok(json!({"chatId": args.chat}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameArgs {
    chat: String,
    title: String,
}

async fn rename_chat(engine: &Engine, args: RenameArgs) -> Result<Value> {
    engine.rename(&args.chat, &args.title).await?;
    Ok(json!({"chatId": args.chat, "title": args.title.trim()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveArgs {
    chat: String,
    project: PathBuf,
}

async fn move_chat(engine: &Engine, args: MoveArgs) -> Result<Value> {
    engine.move_chat(&args.chat, &args.project).await?;
    Ok(json!({"chatId": args.chat}))
}

async fn delete_chat(engine: &Engine, args: ChatArgs) -> Result<Value> {
    engine.delete(&args.chat).await?;
    Ok(json!({"chatId": args.chat}))
}

async fn take_over_chat(engine: &Engine, args: ChatArgs) -> Result<Value> {
    engine.take_over(&args.chat).await?;
    Ok(json!({"chatId": args.chat}))
}

fn find(engine: &Engine, id: &str) -> Result<ChatInfo> {
    engine
        .chats()
        .into_iter()
        .find(|chat| chat.id == id)
        .with_context(|| format!("no chat {id}"))
}

pub(crate) fn summary(chat: &ChatInfo, config: &Config) -> Value {
    let summary = chat.summary.as_ref();
    json!({
        "id": chat.id,
        "title": chat.title,
        "project": config.is_project(&chat.cwd).then(|| project(&chat.cwd)),
        "cwd": chat.cwd,
        "model": summary.and_then(|s| s.model.as_deref()),
        "reasoning": summary.and_then(|s| s.thinking.as_deref()),
        "status": label(chat.status),
        "openElsewhere": chat.elsewhere,
        "lastMessageAt": summary.and_then(|s| s.last_activity),
        "lastMessagePreview": summary.and_then(|s| s.last_prompt.as_deref()),
        "firstPrompt": summary.and_then(|s| s.first_prompt.as_deref()),
        "createdAt": chat.created,
    })
}

fn project(path: &Path) -> Value {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    json!({"id": path, "name": name, "path": path})
}

fn checked(images: Vec<Attachment>) -> Result<Vec<Attachment>> {
    if images.len() > MAX_IMAGES {
        bail!("a message takes at most {MAX_IMAGES} images");
    }
    if let Some(image) = images
        .iter()
        .find(|image| !IMAGE_TYPES.contains(&image.image.mime_type.as_str()))
    {
        bail!("models don't take {} images", image.image.mime_type);
    }
    Ok(images)
}

fn delivery_name(delivery: Delivery) -> &'static str {
    match delivery {
        Delivery::Started => "run",
        Delivery::Queued => "queued",
        Delivery::Handled => "handled",
    }
}

fn label(status: Status) -> &'static str {
    match status {
        Status::Idle => "idle",
        Status::Working => "working",
        Status::AwaitingInput => "awaitingInput",
        Status::Failed => "errored",
        Status::Interrupted => "interrupted",
    }
}
