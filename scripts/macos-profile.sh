# shellcheck shell=bash
# Reading provisioning profiles for the macOS builds. Source this file.

# profile_value <profile> <PlistBuddy path>: prints the value, fails without it.
profile_value() {
    local plist rc=0
    plist="$(mktemp)" || return 1
    if security cms -D -i "$1" -o "$plist" 2>/dev/null; then
        /usr/libexec/PlistBuddy -c "Print $2" "$plist" 2>/dev/null || rc=1
    else
        rc=1
    fi
    rm -f "$plist"
    return "$rc"
}

# require_push_profile <profile> <bundle id>: the profile must allow production
# push for that app. Sets PROFILE_TEAM and PROFILE_APP_ID.
require_push_profile() {
    local profile="$1" bundle="$2" environment app_id
    environment="$(profile_value "$profile" ':Entitlements:com.apple.developer.aps-environment')" || environment=""
    if [[ "$environment" != "production" ]]; then
        echo "error: $profile does not carry com.apple.developer.aps-environment = production." >&2
        echo "An app signed with that entitlement would not start. Turn on Push Notifications for $bundle" >&2
        echo "in the Apple Developer account, then make and download the profile again." >&2
        return 1
    fi
    PROFILE_TEAM="$(profile_value "$profile" ':Entitlements:com.apple.developer.team-identifier')" || PROFILE_TEAM=""
    app_id="$(profile_value "$profile" ':Entitlements:com.apple.application-identifier')" || app_id=""
    if [[ -z "$PROFILE_TEAM" || "$app_id" != "$PROFILE_TEAM.$bundle" ]]; then
        echo "error: $profile is not for $bundle (application identifier: ${app_id:-none})" >&2
        return 1
    fi
    PROFILE_APP_ID="$app_id"
}

# write_push_entitlements <file>: for the profile require_push_profile accepted.
write_push_entitlements() {
    cat > "$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>com.apple.developer.aps-environment</key>
	<string>production</string>
	<key>com.apple.application-identifier</key>
	<string>$PROFILE_APP_ID</string>
	<key>com.apple.developer.team-identifier</key>
	<string>$PROFILE_TEAM</string>
</dict>
</plist>
PLIST
}
