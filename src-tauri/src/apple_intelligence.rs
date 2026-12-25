use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};

// Define the response structure from Swift
#[repr(C)]
pub struct AppleLLMResponse {
    pub response: *mut c_char,
    pub success: c_int,
    pub error_message: *mut c_char,
}

// Link to the Swift functions
extern "C" {
    pub fn is_apple_intelligence_available() -> c_int;
    pub fn free_apple_llm_response(response: *mut AppleLLMResponse);
}

// Safe wrapper functions
pub fn check_apple_intelligence_availability() -> bool {
    // SAFETY: no arguments; the Swift side checks the OS version itself and returns a
    // plain C int.
    unsafe { is_apple_intelligence_available() == 1 }
}

// Link to the Swift function for system prompt support
extern "C" {
    pub fn process_text_with_system_prompt_apple(
        system_prompt: *const c_char,
        user_content: *const c_char,
        max_tokens: i32,
    ) -> *mut AppleLLMResponse;
}

/// Process text with Apple Intelligence using separate system prompt and user content
pub fn process_text_with_system_prompt(
    system_prompt: &str,
    user_content: &str,
    max_tokens: i32,
) -> Result<String, String> {
    let system_cstr = CString::new(system_prompt).map_err(|e| e.to_string())?;
    let user_cstr = CString::new(user_content).map_err(|e| e.to_string())?;

    // SAFETY: `system_cstr`/`user_cstr` are valid NUL-terminated strings for the
    // call. A non-null response is a valid AppleLLMResponse we own; `response`
    // and `error_message` are C strings valid until free_apple_llm_response.
    let result = unsafe {
        let response_ptr = process_text_with_system_prompt_apple(
            system_cstr.as_ptr(),
            user_cstr.as_ptr(),
            max_tokens,
        );
        if response_ptr.is_null() {
            return Err("Null response from Apple LLM".to_string());
        }
        let response = &*response_ptr;

        let result = if response.success == 1 {
            if response.response.is_null() {
                Ok(String::new())
            } else {
                Ok(CStr::from_ptr(response.response)
                    .to_string_lossy()
                    .into_owned())
            }
        } else {
            let error_c_str = if !response.error_message.is_null() {
                CStr::from_ptr(response.error_message)
            } else {
                c"Unknown error"
            };
            Err(error_c_str.to_string_lossy().into_owned())
        };

        free_apple_llm_response(response_ptr);
        result
    };

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_availability() {
        let available = check_apple_intelligence_availability();
        println!("Apple Intelligence available: {}", available);
    }
}
