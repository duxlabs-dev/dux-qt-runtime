//! The four functions of libpam that take to authenticate somebody.
//!
//! Only the system's libpam knows its modules, which are made for it. It is opened when needed, so that everything
//! else works without it.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;

use libloading::Library;

pub const SUCCESS: c_int = 0;
pub const AUTH_ERR: c_int = 7;
pub const MAXTRIES: c_int = 11;
const BUF_ERR: c_int = 5;

pub const PROMPT_ECHO_OFF: c_int = 1;
pub const PROMPT_ECHO_ON: c_int = 2;
pub const ERROR_MSG: c_int = 3;

/// Gets the style and the text of a message, and returns the response to it if it takes one.
pub type Converse<'a> = &'a mut dyn FnMut(c_int, &CStr) -> Option<std::ffi::CString>;

/// The code of PAM, and what it says about it.
pub struct Failure {
    pub code: c_int,
    pub message: String,
}

pub enum Failed {
    /// There is no libpam that has what it takes.
    Unavailable(libloading::Error),
    Start(Failure),
    Authenticate(Failure),
}

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

type Callback = extern "C" fn(c_int, *const *const Message, *mut *mut Response, *mut c_void) -> c_int;

#[repr(C)]
struct Conversation {
    callback: Callback,
    data: *mut c_void,
}

type Handle = *mut c_void;
type Start =
    unsafe extern "C" fn(*const c_char, *const c_char, *const Conversation, *const c_char, *mut Handle) -> c_int;
type WithCode = unsafe extern "C" fn(Handle, c_int) -> c_int;
type Describe = unsafe extern "C" fn(Handle, c_int) -> *const c_char;

/// Authenticates `user` with the modules that the file `config` in `directory` names.
pub fn authenticate(directory: &CStr, config: &CStr, user: &CStr, mut converse: Converse) -> Result<(), Failed> {
    // SAFETY: loading libpam runs no code but its own initializers, which have no requirements.
    let library = unsafe { Library::new("libpam.so.0") }.map_err(Failed::Unavailable)?;
    // SAFETY: the type is that of the function in security/pam_appl.h, as are those below.
    let start = unsafe { library.get::<Start>(b"pam_start_confdir\0") }.map_err(Failed::Unavailable)?;
    // SAFETY: as above.
    let authenticate = unsafe { library.get::<WithCode>(b"pam_authenticate\0") }.map_err(Failed::Unavailable)?;
    // SAFETY: as above.
    let end = unsafe { library.get::<WithCode>(b"pam_end\0") }.map_err(Failed::Unavailable)?;
    // SAFETY: as above.
    let describe = unsafe { library.get::<Describe>(b"pam_strerror\0") }.map_err(Failed::Unavailable)?;
    let failure = |handle, code| {
        // SAFETY: pam_strerror doesn't look at the handle, and returns a static string or null.
        let text = unsafe { describe(handle, code) };
        let message = if text.is_null() {
            String::new()
        } else {
            // SAFETY: it is not null, so it is that string.
            unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
        };
        Failure { code, message }
    };

    let conversation = Conversation { callback: respond, data: (&raw mut converse).cast() };
    let mut handle: Handle = null_mut();
    // SAFETY: the strings end with a null, and libpam copies them and the conversation, whose data outlives the handle.
    let code =
        unsafe { start(config.as_ptr(), user.as_ptr(), &raw const conversation, directory.as_ptr(), &raw mut handle) };
    if code != SUCCESS {
        return Err(Failed::Start(failure(null_mut(), code)));
    }
    // SAFETY: pam_start made the handle, and nothing else uses it.
    let code = unsafe { authenticate(handle, 0) };
    let result = if code == SUCCESS { Ok(()) } else { Err(Failed::Authenticate(failure(handle, code))) };
    // SAFETY: as above, and it isn't used after this.
    unsafe { end(handle, code) };
    result
}

extern "C" fn respond(
    count: c_int,
    messages: *const *const Message,
    responses: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    let count = usize::try_from(count).unwrap_or(0);
    // SAFETY: `authenticate` passed a pointer to this, and waits in libpam while this runs.
    let converse = unsafe { &mut *data.cast::<Converse>() };
    // SAFETY: calloc has no requirements. libpam frees the responses, so they have to come from it.
    let answers: *mut Response = unsafe { libc::calloc(count.max(1), size_of::<Response>()) }.cast();
    if answers.is_null() {
        return BUF_ERR;
    }
    if count > 0 {
        // SAFETY: libpam passes an array of `count` pointers, which are never null, to messages.
        let messages = unsafe { std::slice::from_raw_parts(messages.cast::<&Message>(), count) };
        // SAFETY: there is room for `count` responses, whose fields may be zero, and only this has the pointer.
        let answers = unsafe { std::slice::from_raw_parts_mut(answers, count) };
        for (message, answer) in messages.iter().zip(answers) {
            // SAFETY: a text that is not null ends with a null.
            let text = if message.text.is_null() { c"" } else { unsafe { CStr::from_ptr(message.text) } };
            if let Some(response) = converse(message.style, text) {
                // SAFETY: strdup copies a string that ends with a null.
                answer.text = unsafe { libc::strdup(response.as_ptr()) };
            }
        }
    }
    // SAFETY: libpam passes a place for the pointer, and takes over what it points to.
    unsafe { *responses = answers };
    SUCCESS
}
