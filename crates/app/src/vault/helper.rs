//! Talks to the small program that keeps the key for the Mac app (`mac/key/key.c`,
//! which also says why it exists). It only comes with the signed downloads.
//!
//! Both sides check each other's signature. The helper does it so that no other
//! program gets the key. The app does it because a copy of the app keeps its
//! signature when the helper in it is swapped, and a false helper could name a
//! computer to trust. macOS does the checking, for every message.

use anyhow::{Result, bail};
use block2::{Block, RcBlock};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;

const NAME: &CStr = c"io.github.ntbnaren7.abrakeydabra.key";
const ONLY_THE_HELPER: &CStr = c"identifier \"io.github.ntbnaren7.abrakeydabra.key\" and certificate leaf = H\"5528a94342c614502ac414885d24c0c2d50005cc\"";

type Object = *mut c_void;

#[allow(non_upper_case_globals)]
unsafe extern "C" {
    static _xpc_type_dictionary: c_void;
    static _xpc_error_key_description: *const c_char;
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_set_peer_code_signing_requirement(connection: Object, rule: *const c_char) -> c_int;
    fn xpc_connection_set_event_handler(connection: Object, handler: &Block<dyn Fn(Object)>);
    fn xpc_connection_resume(connection: Object);
    fn xpc_connection_cancel(connection: Object);
    fn xpc_connection_send_message_with_reply_sync(connection: Object, message: Object) -> Object;
    fn xpc_dictionary_create(keys: *const *const c_char, values: *const Object, count: usize) -> Object;
    fn xpc_dictionary_set_data(dictionary: Object, key: *const c_char, bytes: *const c_void, length: usize);
    fn xpc_dictionary_get_data(dictionary: Object, key: *const c_char, length: *mut usize) -> *const c_void;
    fn xpc_dictionary_get_int64(dictionary: Object, key: *const c_char) -> i64;
    fn xpc_dictionary_get_string(dictionary: Object, key: *const c_char) -> *const c_char;
    fn xpc_get_type(object: Object) -> *const c_void;
    fn xpc_release(object: Object);
}

/// Is it part of this app? Not in builds you make yourself.
pub fn exists() -> bool {
    let Ok(program) = std::env::current_exe() else { return false };
    let helper = format!("../XPCServices/{}.xpc", NAME.to_string_lossy());
    program.parent().is_some_and(|folder| folder.join(helper).exists())
}

/// What the keychain said, and what was stored.
pub struct Answer {
    pub status: i32,
    pub bytes: Vec<u8>,
}

/// Save these bytes, or read what is saved.
pub fn ask(save: Option<&[u8]>) -> Result<Answer> {
    // The helper leaves after each answer. A question that reaches it while it
    // does gets lost, and asking the same again is harmless.
    let mut result = ask_once(save);
    for _ in 0..2 {
        if result.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        result = ask_once(save);
    }
    result
}

fn ask_once(save: Option<&[u8]>) -> Result<Answer> {
    unsafe {
        let connection = xpc_connection_create(NAME.as_ptr(), null_mut());
        let refused = xpc_connection_set_peer_code_signing_requirement(connection, ONLY_THE_HELPER.as_ptr()) != 0;
        // It must have one. Errors also arrive as the reply.
        xpc_connection_set_event_handler(connection, &RcBlock::new(|_: Object| {}));
        xpc_connection_resume(connection);
        let result = if refused {
            Err("macOS did not accept the rule for the helper".to_string())
        } else {
            let request = xpc_dictionary_create(std::ptr::null(), std::ptr::null(), 0);
            if let Some(bytes) = save {
                xpc_dictionary_set_data(request, c"save".as_ptr(), bytes.as_ptr().cast(), bytes.len());
            }
            let reply = xpc_connection_send_message_with_reply_sync(connection, request);
            let answer = read(reply);
            xpc_release(request);
            xpc_release(reply);
            answer
        };
        xpc_connection_cancel(connection);
        xpc_release(connection);
        match result {
            Ok(answer) => Ok(answer),
            Err(why) => bail!("the helper that keeps the key did not answer: {why}"),
        }
    }
}

unsafe fn read(reply: Object) -> Result<Answer, String> {
    unsafe {
        if xpc_get_type(reply) != &raw const _xpc_type_dictionary {
            let why = xpc_dictionary_get_string(reply, _xpc_error_key_description);
            return Err(if why.is_null() { "unknown".into() } else { CStr::from_ptr(why).to_string_lossy().into() });
        }
        let mut length = 0;
        let bytes = xpc_dictionary_get_data(reply, c"data".as_ptr(), &mut length);
        let bytes =
            if bytes.is_null() { Vec::new() } else { std::slice::from_raw_parts(bytes.cast(), length).to_vec() };
        Ok(Answer { status: xpc_dictionary_get_int64(reply, c"status".as_ptr()) as i32, bytes })
    }
}
