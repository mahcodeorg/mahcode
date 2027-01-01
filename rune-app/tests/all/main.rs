// Support modules (frame_support, support, etc.) are loaded by multiple #[path] test files.
#![allow(clippy::duplicate_mod)]

mod listing;

#[path = "../android_phone_fixes.rs"]
mod android_phone_fixes;
#[path = "../attach_locked.rs"]
mod attach_locked;
#[path = "../attach_menu.rs"]
mod attach_menu;
#[path = "../automations_page.rs"]
mod automations_page;
#[path = "../background_process.rs"]
mod background_process;
#[path = "../bot_create.rs"]
mod bot_create;
#[path = "../bot_create_entry.rs"]
mod bot_create_entry;
#[path = "../bot_drag.rs"]
mod bot_drag;
#[path = "../bot_drag_perf.rs"]
mod bot_drag_perf;
#[path = "../bot_fork.rs"]
mod bot_fork;
#[path = "../bot_menu.rs"]
mod bot_menu;
#[path = "../bot_order.rs"]
mod bot_order;
#[path = "../bot_sessions.rs"]
mod bot_sessions;
#[path = "../branch_picker/mod.rs"]
mod branch_picker;
#[path = "../chat_files.rs"]
mod chat_files;
#[path = "../combine_sessions.rs"]
mod combine_sessions;
#[path = "../compaction_and_context.rs"]
mod compaction_and_context;
#[path = "../compaction_perf.rs"]
mod compaction_perf;
#[path = "../composer.rs"]
mod composer;
#[path = "../composer_attachments.rs"]
mod composer_attachments;
#[path = "../composer_attachments_fixes.rs"]
mod composer_attachments_fixes;
#[path = "../composer_menus.rs"]
mod composer_menus;
#[path = "../context_bar.rs"]
mod context_bar;
#[path = "../copy_message.rs"]
mod copy_message;
#[path = "../copy_tools.rs"]
mod copy_tools;
#[path = "../diff_card_faults.rs"]
mod diff_card_faults;
#[path = "../diff_gallery.rs"]
mod diff_gallery;
#[path = "../diff_perf.rs"]
mod diff_perf;
#[path = "../diff_transcript.rs"]
mod diff_transcript;
#[path = "../diff_transcript_behavior.rs"]
mod diff_transcript_behavior;
#[path = "../disabled_buttons.rs"]
mod disabled_buttons;
#[path = "../flat_list.rs"]
mod flat_list;
#[path = "../follow_scroll.rs"]
mod follow_scroll;
#[path = "../frame_phone.rs"]
mod frame_phone;
#[path = "../frame_phone_more.rs"]
mod frame_phone_more;
#[path = "../frame_wide.rs"]
mod frame_wide;
#[path = "../handoff/mod.rs"]
mod handoff;
#[path = "../headless.rs"]
mod headless;
#[path = "../layout_ops.rs"]
mod layout_ops;
#[path = "../layout_sync.rs"]
mod layout_sync;
#[path = "../layout_sync_fixes.rs"]
mod layout_sync_fixes;
#[path = "../left_menu_l2.rs"]
mod left_menu_l2;
#[path = "../left_menu_l2_resize.rs"]
mod left_menu_l2_resize;
#[path = "../live.rs"]
mod live;
#[path = "../live_rows.rs"]
mod live_rows;
#[path = "../living_avatars.rs"]
mod living_avatars;
#[path = "../loading_motion.rs"]
mod loading_motion;
#[path = "../loading_pictures.rs"]
mod loading_pictures;
#[path = "../macos_chrome.rs"]
mod macos_chrome;
#[path = "../mail_card_live.rs"]
mod mail_card_live;
#[path = "../memories_load_guard.rs"]
mod memories_load_guard;
#[path = "../memories_page.rs"]
mod memories_page;
#[path = "../memories_page_review.rs"]
mod memories_page_review;
#[path = "../message_entrance.rs"]
mod message_entrance;
#[path = "../message_entrance_path.rs"]
mod message_entrance_path;
#[path = "../model_switch/mod.rs"]
mod model_switch;
#[path = "../model_switch_icons.rs"]
mod model_switch_icons;
#[path = "../new_project_dialog.rs"]
mod new_project_dialog;
#[path = "../new_session_draft.rs"]
mod new_session_draft;
#[path = "../new_session_failures.rs"]
mod new_session_failures;
#[path = "../new_session_files.rs"]
mod new_session_files;
#[path = "../new_workspace_dialog.rs"]
mod new_workspace_dialog;
#[path = "../onboarding_auth.rs"]
mod onboarding_auth;
#[path = "../onboarding_bot.rs"]
mod onboarding_bot;
#[path = "../onboarding_flow.rs"]
mod onboarding_flow;
#[path = "../onboarding_rules.rs"]
mod onboarding_rules;
#[path = "../onboarding_utility.rs"]
mod onboarding_utility;
#[path = "../overview.rs"]
mod overview;
#[path = "../overview_compact.rs"]
mod overview_compact;
#[path = "../permission_mode.rs"]
mod permission_mode;
#[path = "../phone_insets.rs"]
mod phone_insets;
#[path = "../phone_sheet.rs"]
mod phone_sheet;
#[path = "../picker.rs"]
mod picker;
#[path = "../picture_viewer.rs"]
mod picture_viewer;
#[path = "../pictures_in_chat.rs"]
mod pictures_in_chat;
#[path = "../preferences.rs"]
mod preferences;
#[path = "../preferences_saving.rs"]
mod preferences_saving;
#[path = "../preferences_schedules.rs"]
mod preferences_schedules;
#[path = "../preferences_telegram.rs"]
mod preferences_telegram;
#[path = "../processes_model.rs"]
mod processes_model;
#[path = "../processes_ui.rs"]
mod processes_ui;
#[path = "../project_list.rs"]
mod project_list;
#[path = "../prompts.rs"]
mod prompts;
#[path = "../prompts_review.rs"]
mod prompts_review;
#[path = "../rail_model.rs"]
mod rail_model;
#[path = "../rail_ui.rs"]
mod rail_ui;
#[path = "../relay_channel.rs"]
mod relay_channel;
#[path = "../relay_flow.rs"]
mod relay_flow;
#[path = "../relay_pair_ui.rs"]
mod relay_pair_ui;
#[path = "../relay_pairing.rs"]
mod relay_pairing;
#[path = "../relay_proto.rs"]
mod relay_proto;
#[path = "../servers_auth.rs"]
mod servers_auth;
#[path = "../servers_edit.rs"]
mod servers_edit;
#[path = "../servers_probes.rs"]
mod servers_probes;
#[path = "../servers_transport.rs"]
mod servers_transport;
#[path = "../servers_ui.rs"]
mod servers_ui;
#[path = "../session_card.rs"]
mod session_card;
#[path = "../session_chat.rs"]
mod session_chat;
#[path = "../session_detail_hover.rs"]
mod session_detail_hover;
#[path = "../session_entry_points.rs"]
mod session_entry_points;
#[path = "../session_menu.rs"]
mod session_menu;
#[path = "../session_reopen.rs"]
mod session_reopen;
#[path = "../settings_automations.rs"]
mod settings_automations;
#[path = "../settings_devices.rs"]
mod settings_devices;
#[path = "../settings_general_appearance.rs"]
mod settings_general_appearance;
#[path = "../settings_general_appearance_fixes.rs"]
mod settings_general_appearance_fixes;
#[path = "../settings_mcp.rs"]
mod settings_mcp;
#[path = "../settings_models.rs"]
mod settings_models;
#[path = "../settings_permissions.rs"]
mod settings_permissions;
#[path = "../settings_quota.rs"]
mod settings_quota;
#[path = "../settings_server.rs"]
mod settings_server;
#[path = "../settings_speech.rs"]
mod settings_speech;
#[path = "../settings_telegram.rs"]
mod settings_telegram;
#[path = "../settings_telegram_polling.rs"]
mod settings_telegram_polling;
#[path = "../settings_window.rs"]
mod settings_window;
#[path = "../shimmer_cost.rs"]
mod shimmer_cost;
#[path = "../shimmer_glyphs.rs"]
mod shimmer_glyphs;
#[path = "../shimmer_places.rs"]
mod shimmer_places;
#[path = "../sidebar.rs"]
mod sidebar;
#[path = "../sidebar_perf.rs"]
mod sidebar_perf;
#[path = "../sidebar_tabs.rs"]
mod sidebar_tabs;
#[path = "../socket.rs"]
mod socket;
#[path = "../space_dialogs.rs"]
mod space_dialogs;
#[path = "../space_groups.rs"]
mod space_groups;
#[path = "../space_menu.rs"]
mod space_menu;
#[path = "../status_bar.rs"]
mod status_bar;
#[path = "../status_bar_live.rs"]
mod status_bar_live;
#[path = "../step1_motion.rs"]
mod step1_motion;
#[path = "../step2_compaction.rs"]
mod step2_compaction;
#[path = "../step2b_activity.rs"]
mod step2b_activity;
#[path = "../step2c_activity_and_compaction.rs"]
mod step2c_activity_and_compaction;
#[path = "../step3_compaction_fixes.rs"]
mod step3_compaction_fixes;
#[path = "../step3_compaction_live.rs"]
mod step3_compaction_live;
#[path = "../subagents.rs"]
mod subagents;
#[path = "../tab_strip.rs"]
mod tab_strip;
#[path = "../tall_mail_card.rs"]
mod tall_mail_card;
#[path = "../telemetry.rs"]
mod telemetry;
#[path = "../text_selection.rs"]
mod text_selection;
#[path = "../thinking_block.rs"]
mod thinking_block;
#[path = "../thinking_motion.rs"]
mod thinking_motion;
#[path = "../tool_groups.rs"]
mod tool_groups;
#[path = "../waiting_banner.rs"]
mod waiting_banner;
#[path = "../working_line.rs"]
mod working_line;
