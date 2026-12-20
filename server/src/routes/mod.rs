pub mod attachments;
pub mod auth;
pub mod billing;
pub mod channels;
pub mod community;
pub mod events;
pub mod expression;
pub mod invites;
pub mod messages;
pub mod misc;
pub mod moderation;
pub mod profile;
pub mod reading;
pub mod servers;
pub mod staff;
pub mod stickers;
pub mod threads;
pub mod users;
pub mod voicemsg;
pub mod webhooks;

use crate::state::AppState;
use axum::routing::{delete, get, patch, post, put};
use axum::Router;

pub fn api(upload_limit: usize) -> Router<AppState> {
    Router::new()
        // Instance and health
        .route("/health", get(misc::health))
        // Rich presence and connected accounts
        .route("/applications/detectable", get(crate::activity::detectable))
        .route("/connections", get(crate::connections::providers))
        .route("/connections/{kind}/callback", get(crate::connections::callback))
        .route("/users/@me/connections", get(crate::connections::list))
        .route(
            "/users/@me/connections/{kind}/authorize",
            post(crate::connections::authorize),
        )
        .route(
            "/users/@me/connections/{connection_id}",
            patch(crate::connections::update).delete(crate::connections::remove),
        )
        .route("/instance", get(misc::instance))
        .route("/reports", post(misc::create_report))
        // Owner and staff dashboard
        .route("/staff/@me", get(staff::me))
        .route("/staff/stats", get(staff::stats))
        .route("/staff/users", get(staff::users))
        .route("/staff/users/{user_id}", get(staff::user))
        .route("/staff/users/{user_id}/rank", put(staff::set_rank))
        .route(
            "/staff/users/{user_id}/badges/{badge}",
            put(staff::give_badge).delete(staff::remove_badge),
        )
        .route("/staff/users/{user_id}/{action}", post(staff::user_action))
        .route("/staff/team", get(staff::team))
        .route("/staff/servers", get(staff::servers))
        .route(
            "/staff/servers/{server_id}",
            get(staff::server)
                .patch(staff::update_server)
                .delete(staff::delete_server),
        )
        .route("/staff/reports", get(staff::reports))
        .route("/staff/reports/{report_id}", post(staff::report_action))
        .route(
            "/staff/messages/{message_id}",
            delete(staff::delete_message),
        )
        .route("/staff/audit", get(staff::audit))
        .route("/staff/system", get(staff::system))
        // Billing: Phoenix Plus, donations, Flares, the Shop, gifts, and the marketplace
        .route("/billing", get(billing::overview))
        .route("/billing/plus", post(billing::subscribe_plus))
        .route("/billing/plus/gift", post(billing::gift_plus))
        .route("/billing/donate", post(billing::donate))
        .route("/billing/subscriptions/{subscription_id}/cancel", post(billing::cancel))
        .route("/billing/payments/{payment_id}", get(billing::payment))
        .route("/billing/webhooks/stripe", post(billing::stripe_webhook))
        .route("/users/@me/flares", get(crate::flares::mine).post(crate::flares::buy))
        .route("/users/@me/flares/{flare_id}", put(crate::flares::apply))
        .route("/servers/{server_id}/flares", get(crate::flares::server))
        .route("/shop", get(crate::shop::catalog))
        .route("/shop/items/{item_id}/purchase", post(crate::shop::buy))
        .route("/users/@me/cosmetics", put(crate::shop::equip))
        .route("/users/@me/gifts", get(crate::shop::my_gifts))
        .route("/gifts/{code}", get(crate::shop::preview))
        .route("/gifts/{code}/claim", post(crate::shop::claim))
        .route("/marketplace", get(crate::marketplace::list))
        .route("/marketplace/listings", post(crate::marketplace::create))
        .route("/marketplace/listings/{listing_id}", patch(crate::marketplace::update))
        .route("/marketplace/listings/{listing_id}/purchase", post(crate::marketplace::purchase))
        .route("/marketplace/listings/{listing_id}/entitlements", get(crate::marketplace::check))
        .route("/users/@me/entitlements", get(crate::marketplace::my_entitlements))
        .route("/users/@me/earnings", get(crate::marketplace::earnings))
        .route("/users/@me/payout-account", post(crate::marketplace::payout_account))
        .route("/users/@me/payouts", post(crate::marketplace::request_payout))
        .route("/staff/revenue", get(billing::staff_revenue))
        .route("/staff/users/{user_id}/perks", post(billing::staff_grant))
        .route("/staff/payments/{payment_id}/refund", post(billing::staff_refund))
        .route("/staff/payouts", get(crate::marketplace::staff_payouts))
        .route("/staff/payouts/{payout_id}", post(crate::marketplace::staff_decide))
        .route("/staff/shop/items", get(crate::shop::staff_items).post(crate::shop::staff_create))
        .route("/staff/shop/items/{item_id}", patch(crate::shop::staff_update))
        // Auth
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/mfa/setup", post(auth::mfa_setup))
        .route("/auth/mfa/enable", post(auth::mfa_enable))
        .route("/auth/mfa/disable", post(auth::mfa_disable))
        // Users, friends, DMs
        .route(
            "/users/@me",
            get(users::me)
                .patch(users::update_me)
                .delete(profile::delete_account),
        )
        .route("/users/@me/settings", patch(profile::update_settings))
        .route("/users/@me/account", patch(profile::update_account))
        .route("/users/@me/sessions", get(profile::sessions))
        .route(
            "/users/@me/sessions/{session_id}",
            delete(profile::revoke_session),
        )
        .route("/users/@me/notes/{user_id}", put(profile::put_note))
        .route("/users/{user_id}/profile", get(profile::profile))
        .route("/users/@me/servers", get(users::my_servers))
        .route(
            "/users/@me/channels",
            get(users::my_dms).post(users::open_dm),
        )
        .route(
            "/users/@me/relationships",
            get(users::relationships).post(users::send_friend_request),
        )
        .route(
            "/users/@me/relationships/{user_id}",
            put(users::put_relationship).delete(users::delete_relationship),
        )
        .route("/users/{user_id}", get(users::get_user))
        // Nests
        .route("/users/@me/nests", get(crate::nests::mine))
        .route("/nests", post(crate::nests::create))
        .route(
            "/nests/{nest_id}",
            get(crate::nests::get)
                .patch(crate::nests::update)
                .delete(crate::nests::remove),
        )
        .route(
            "/nests/{nest_id}/members/{user_id}",
            put(crate::nests::add).delete(crate::nests::kick),
        )
        .route(
            "/nests/{nest_id}/board",
            get(crate::nests::board).post(crate::nests::add_item),
        )
        .route(
            "/nests/{nest_id}/board/{item_id}",
            patch(crate::nests::edit_item).delete(crate::nests::delete_item),
        )
        .route(
            "/nests/{nest_id}/notes",
            get(crate::nests::notes).put(crate::nests::save_notes),
        )
        .route("/nests/{nest_id}/media", get(crate::nests::media))
        .route("/servers/{server_id}/nests", get(crate::nests::for_server))
        // Creator tools
        .route(
            "/servers/{server_id}/creator",
            get(crate::creator::overview).patch(crate::creator::update_settings),
        )
        .route("/servers/{server_id}/creator/tiers", post(crate::creator::create_tier))
        .route(
            "/servers/{server_id}/creator/tiers/{tier_id}",
            patch(crate::creator::update_tier).delete(crate::creator::retire_tier),
        )
        .route(
            "/servers/{server_id}/creator/tiers/{tier_id}/subscribe",
            post(crate::creator::subscribe),
        )
        .route(
            "/servers/{server_id}/creator/subscription",
            delete(crate::creator::cancel),
        )
        .route("/servers/{server_id}/creator/tips", post(crate::creator::tip))
        .route(
            "/servers/{server_id}/creator/drops",
            get(crate::creator::drops).post(crate::creator::create_drop),
        )
        .route(
            "/servers/{server_id}/creator/drops/{drop_id}",
            delete(crate::creator::delete_drop),
        )
        .route(
            "/servers/{server_id}/creator/dashboard",
            get(crate::creator::dashboard),
        )
        // End-to-end encryption and disappearing messages
        .route(
            "/users/@me/devices",
            get(crate::privacy::my_devices).post(crate::privacy::add_device),
        )
        .route(
            "/users/@me/devices/{device_id}",
            put(crate::privacy::touch_device).delete(crate::privacy::remove_device),
        )
        .route("/users/{user_id}/devices", get(crate::privacy::user_devices))
        .route("/channels/{channel_id}/devices", get(crate::privacy::channel_devices))
        .route("/channels/{channel_id}/e2ee/signal", post(crate::privacy::signal))
        .route("/channels/{channel_id}/privacy", patch(crate::privacy::update_settings))
        // Servers
        .route("/servers", post(servers::create))
        .route(
            "/servers/{server_id}",
            get(servers::get)
                .patch(servers::update)
                .delete(servers::remove),
        )
        .route(
            "/servers/{server_id}/channels",
            get(channels::list).post(channels::create),
        )
        .route("/servers/{server_id}/members", get(servers::members))
        .route(
            "/servers/{server_id}/members/{user_id}",
            delete(servers::kick).patch(servers::update_member),
        )
        // Community: rules screening and discovery
        .route(
            "/servers/{server_id}/screening/@me",
            put(community::accept_screening),
        )
        .route(
            "/servers/{server_id}/events",
            get(events::list).post(events::create),
        )
        .route(
            "/servers/{server_id}/events/{event_id}",
            patch(events::update).delete(events::remove),
        )
        .route(
            "/servers/{server_id}/events/{event_id}/users",
            get(events::users),
        )
        .route(
            "/servers/{server_id}/events/{event_id}/users/@me",
            put(events::interested).delete(events::interested),
        )
        .route("/discovery", get(community::list))
        .route("/discovery/{server_id}/join", post(community::join))
        .route(
            "/servers/{server_id}/roles",
            get(servers::roles).post(servers::create_role),
        )
        .route(
            "/servers/{server_id}/roles/{role_id}",
            patch(servers::update_role).delete(servers::delete_role),
        )
        .route(
            "/servers/{server_id}/members/{user_id}/roles/{role_id}",
            put(servers::add_member_role).delete(servers::remove_member_role),
        )
        .route(
            "/servers/{server_id}/invites",
            get(invites::list_for_server),
        )
        // Channels and messages
        .route(
            "/channels/{channel_id}",
            get(channels::get)
                .patch(channels::update)
                .delete(channels::remove),
        )
        .route(
            "/channels/{channel_id}/permissions/{target_id}",
            put(channels::put_overwrite).delete(channels::delete_overwrite),
        )
        .route("/channels/{channel_id}/typing", post(channels::typing))
        .route(
            "/channels/{channel_id}/threads",
            get(threads::list).post(threads::create),
        )
        .route(
            "/channels/{channel_id}/thread-members",
            get(threads::members),
        )
        .route(
            "/channels/{channel_id}/thread-members/{user_id}",
            put(threads::add).delete(threads::remove),
        )
        .route(
            "/channels/{channel_id}/messages/bulk-delete",
            post(moderation::bulk_delete),
        )
        // Moderation
        .route("/servers/{server_id}/bans", get(moderation::bans))
        .route(
            "/servers/{server_id}/bans/{user_id}",
            put(moderation::ban).delete(moderation::unban),
        )
        .route(
            "/servers/{server_id}/members/{user_id}/timeout",
            put(moderation::timeout),
        )
        .route(
            "/servers/{server_id}/members/{user_id}/moderation",
            get(moderation::history),
        )
        .route(
            "/servers/{server_id}/members/{user_id}/notes",
            post(moderation::add_note),
        )
        .route(
            "/servers/{server_id}/members/{user_id}/notes/{note_id}",
            delete(moderation::delete_note),
        )
        .route("/servers/{server_id}/audit-log", get(crate::audit::list))
        .route(
            "/servers/{server_id}/automod/rules",
            get(crate::automod::list).post(crate::automod::create),
        )
        .route(
            "/servers/{server_id}/automod/rules/{rule_id}",
            patch(crate::automod::update).delete(crate::automod::remove),
        )
        .route("/channels/{channel_id}/voice", post(crate::voice::join))
        .route(
            "/channels/{channel_id}/voice-states/{user_id}",
            patch(crate::voice::update_stage_state),
        )
        .route("/channels/{channel_id}/invites", post(invites::create))
        .route(
            "/channels/{channel_id}/messages",
            get(messages::list).post(messages::create),
        )
        .route(
            "/channels/{channel_id}/messages/{message_id}",
            get(messages::get)
                .patch(messages::edit)
                .delete(messages::remove),
        )
        .route(
            "/channels/{channel_id}/messages/{message_id}/reactions/{emoji}/@me",
            put(messages::react).delete(messages::unreact),
        )
        // Files and link previews
        // Read states, pins, and search
        .route(
            "/channels/{channel_id}/messages/{message_id}/ack",
            post(reading::ack),
        )
        .route("/servers/{server_id}/ack", post(reading::ack_server))
        .route("/channels/{channel_id}/pins", get(reading::pins))
        .route(
            "/channels/{channel_id}/pins/{message_id}",
            put(reading::pin).delete(reading::unpin),
        )
        .route(
            "/channels/{channel_id}/messages/search",
            get(reading::search_channel),
        )
        .route(
            "/servers/{server_id}/messages/search",
            get(reading::search_server),
        )
        .route(
            "/channels/{channel_id}/attachments",
            post(attachments::upload).layer(axum::extract::DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/media",
            post(attachments::upload_media)
                .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)),
        )
        .route(
            "/attachments/{attachment_id}/{filename}",
            get(attachments::serve),
        )
        .route("/media-proxy", get(crate::embeds::media_proxy))
        // The GIF picker
        .route("/gifs/trending", get(crate::gifs::trending))
        .route("/gifs/search", get(crate::gifs::search))
        // Polls, custom emoji, and the mentions inbox
        .route(
            "/channels/{channel_id}/polls/{message_id}/answers/@me",
            put(expression::vote),
        )
        .route(
            "/channels/{channel_id}/polls/{message_id}/expire",
            post(expression::end_poll),
        )
        .route(
            "/servers/{server_id}/emojis",
            get(expression::list_emojis).post(expression::create_emoji),
        )
        .route(
            "/servers/{server_id}/emojis/{emoji_id}",
            patch(expression::rename_emoji).delete(expression::delete_emoji),
        )
        .route("/emojis/{emoji_id}", get(expression::emoji_image))
        // Stickers and the soundboard
        .route(
            "/servers/{server_id}/stickers",
            get(stickers::list_stickers).post(stickers::create_sticker),
        )
        .route(
            "/servers/{server_id}/stickers/{sticker_id}",
            patch(stickers::edit_sticker).delete(stickers::delete_sticker),
        )
        .route("/stickers/{sticker_id}", get(stickers::sticker_image))
        .route(
            "/servers/{server_id}/soundboard-sounds",
            get(stickers::list_sounds).post(stickers::create_sound),
        )
        .route(
            "/servers/{server_id}/soundboard-sounds/{sound_id}",
            patch(stickers::edit_sound).delete(stickers::delete_sound),
        )
        .route("/soundboard-sounds/{sound_id}", get(stickers::sound_file))
        .route("/soundboard-default-sounds", get(stickers::default_sounds))
        .route(
            "/channels/{channel_id}/send-soundboard-sound",
            post(stickers::play_sound),
        )
        // Webhooks
        .route(
            "/channels/{channel_id}/webhooks",
            get(webhooks::list_channel).post(webhooks::create),
        )
        .route("/servers/{server_id}/webhooks", get(webhooks::list_server))
        .route(
            "/webhooks/{webhook_id}",
            get(webhooks::get).patch(webhooks::edit).delete(webhooks::remove),
        )
        .route(
            "/webhooks/{webhook_id}/{token}",
            get(webhooks::get_with_token)
                .post(webhooks::execute)
                .delete(webhooks::remove_with_token),
        )
        .route("/users/@me/mentions", get(expression::mentions_inbox))
        // Voice message transcripts and live captions
        .route(
            "/channels/{channel_id}/messages/{message_id}/transcribe",
            post(voicemsg::retranscribe),
        )
        .route(
            "/channels/{channel_id}/voice/captions",
            post(voicemsg::caption).layer(axum::extract::DefaultBodyLimit::max(1024 * 1024)),
        )
        // Invites
        .route(
            "/invites/{code}",
            get(invites::get)
                .post(invites::accept)
                .delete(invites::revoke),
        )
}

/// Parse a snowflake path segment.
pub fn id(s: &str) -> crate::error::ApiResult<u64> {
    crate::ids::parse(s).ok_or_else(|| crate::error::ApiError::bad("Invalid id."))
}
