// Keeps the secret key and the trusted computer in the login keychain, for the Mac app.
//
// Without a paid Developer ID, macOS lets only the exact build that made a keychain entry read it. After
// an update the app would be refused. So this small program makes the entry instead. Every version of
// the app contains the same finished copy of it, next to this file. NEVER change or rebuild that copy:
// everyone would have to connect their computers once more.
//
// Any program can start a copy of this one, so it answers only the app: macOS compares the signature of
// whoever sends a message with ONLY_THE_APP and drops the others. The app checks this program the same
// way (crates/app/src/vault/helper.rs).
//
// Request:  "save" (data) replaces what is stored; without it, the stored data is wanted.
// Reply:    "status" (int64), 0 or an error of the keychain; "data" when something was read.

#include <Security/Security.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xpc/xpc.h>

// These functions are old but not gone. The newer ones need a paid Developer ID.
#pragma clang diagnostic ignored "-Wdeprecated-declarations"

#define ONLY_THE_APP \
    "identifier \"io.github.ntbnaren7.abrakeydabra\" and " \
    "certificate leaf = H\"5528a94342c614502ac414885d24c0c2d50005cc\""
#define SERVICE "Abrakeydabra"
#define ACCOUNT "trust"
#define MOST 65536 // bytes
#define STAY 15    // seconds. macOS lets a program that ran for less than 10 wait before it starts again.

// Always this one file: the usual search also looks in keychains that other programs added. The home
// folder comes from the user database, because HOME can be faked.
static OSStatus open_login(SecKeychainRef *keychain) {
    struct passwd *user = getpwuid(getuid());
    char path[PATH_MAX];
    if (!user || snprintf(path, sizeof path, "%s/Library/Keychains/login.keychain-db", user->pw_dir) >= (int)sizeof path)
        return errSecNoSuchKeychain;
    return SecKeychainOpen(path, keychain);
}

static OSStatus load(SecKeychainRef keychain, xpc_object_t reply) {
    UInt32 length = 0;
    void *data = NULL;
    OSStatus status = SecKeychainFindGenericPassword(
        keychain, strlen(SERVICE), SERVICE, strlen(ACCOUNT), ACCOUNT, &length, &data, NULL);
    if (status == errSecSuccess) {
        xpc_dictionary_set_data(reply, "data", data, length);
        memset_s(data, length, 0, length);
        SecKeychainItemFreeContent(NULL, data);
    }
    return status;
}

// Replaces the entry. A changed one would keep the access rules of whoever made it.
static OSStatus save(SecKeychainRef keychain, const void *data, size_t length) {
    if (length > MOST) return errSecParam;
    SecKeychainItemRef old = NULL;
    OSStatus status = SecKeychainFindGenericPassword(
        keychain, strlen(SERVICE), SERVICE, strlen(ACCOUNT), ACCOUNT, NULL, NULL, &old);
    if (status == errSecSuccess) {
        status = SecKeychainItemDelete(old);
        CFRelease(old);
    }
    if (status != errSecSuccess && status != errSecItemNotFound) return status;
    return SecKeychainAddGenericPassword(
        keychain, strlen(SERVICE), SERVICE, strlen(ACCOUNT), ACCOUNT, (UInt32)length, data, NULL);
}

static void answer(xpc_connection_t app, xpc_object_t request) {
    xpc_object_t reply = xpc_dictionary_create_reply(request);
    if (!reply) return;
    SecKeychainRef keychain = NULL;
    // macOS would ask the person about entries of other programs. Nobody can judge that question.
    OSStatus status = SecKeychainSetUserInteractionAllowed(FALSE);
    if (status == errSecSuccess) status = open_login(&keychain);
    // When it is locked, reading fails as if the entry were not ours, and deleting still works. That would
    // lose the key.
    SecKeychainStatus state = 0;
    if (status == errSecSuccess) status = SecKeychainGetStatus(keychain, &state);
    if (status == errSecSuccess && !(state & kSecUnlockStateStatus)) status = errSecInteractionNotAllowed;
    if (status == errSecSuccess) {
        size_t length = 0;
        const void *data = xpc_dictionary_get_data(request, "save", &length);
        status = data ? save(keychain, data, length) : load(keychain, reply);
    }
    if (keychain) CFRelease(keychain);
    xpc_dictionary_set_int64(reply, "status", status);
    xpc_connection_send_message(app, reply);
    xpc_release(reply);
}

// Do not stay in memory: the app rarely needs this. A question that arrives at the very end is asked again.
static void leave_later(void) {
    static unsigned latest;
    unsigned mine = ++latest;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, STAY * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (mine == latest) exit(0);
    });
}

static void welcome(xpc_connection_t app) {
    if (xpc_connection_set_peer_code_signing_requirement(app, ONLY_THE_APP) != 0) exit(1);
    // One thing at a time, so that leaving cannot interrupt saving.
    xpc_connection_set_target_queue(app, dispatch_get_main_queue());
    xpc_connection_set_event_handler(app, ^(xpc_object_t event) {
        if (xpc_get_type(event) == XPC_TYPE_DICTIONARY) answer(app, event);
        leave_later();
    });
    xpc_connection_resume(app);
}

int main(void) {
    xpc_main(welcome);
}
