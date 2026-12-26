use super::{failed, Context, Step, MAX_TOKEN};
use crate::value::R;
use std::{ptr, slice};
use windows_sys::Win32::Foundation::{
    SEC_E_OK, SEC_I_COMPLETE_AND_CONTINUE, SEC_I_COMPLETE_NEEDED, SEC_I_CONTINUE_NEEDED,
};
use windows_sys::Win32::Security::Authentication::Identity::{
    AcquireCredentialsHandleW, CompleteAuthToken, DeleteSecurityContext, FreeContextBuffer,
    FreeCredentialsHandle, InitializeSecurityContextW, SecBuffer, SecBufferDesc,
    ISC_REQ_ALLOCATE_MEMORY, SECBUFFER_TOKEN, SECBUFFER_VERSION, SECPKG_CRED_OUTBOUND,
    SECURITY_NATIVE_DREP,
};
use windows_sys::Win32::Security::Credentials::SecHandle;
use zeroize::Zeroizing;

pub(super) struct Negotiate {
    credentials: SecHandle,
    context: SecHandle,
    started: bool,
    target: Vec<u16>,
}

impl Negotiate {
    pub(super) fn acquire(target: &str) -> R<Self> {
        let package: Vec<u16> = "Negotiate".encode_utf16().chain([0]).collect();
        let target = target.encode_utf16().chain([0]).collect();
        let mut credentials = SecHandle::default();
        let mut expiry = 0;
        // Null principal and authentication data request the caller's Windows identity.
        let status = unsafe {
            AcquireCredentialsHandleW(
                ptr::null(),
                package.as_ptr(),
                SECPKG_CRED_OUTBOUND,
                ptr::null(),
                ptr::null(),
                None,
                ptr::null(),
                &mut credentials,
                &mut expiry,
            )
        };
        if status != SEC_E_OK {
            return Err(failed());
        }
        Ok(Self {
            credentials,
            context: SecHandle::default(),
            started: false,
            target,
        })
    }
}

impl Drop for Negotiate {
    fn drop(&mut self) {
        // Both handles are owned here and must be released in this order.
        unsafe {
            if self.started {
                DeleteSecurityContext(&self.context);
            }
            FreeCredentialsHandle(&self.credentials);
        }
    }
}

struct Output(SecBuffer);

impl Drop for Output {
    fn drop(&mut self) {
        if !self.0.pvBuffer.is_null() {
            // ISC_REQ_ALLOCATE_MEMORY transfers ownership to the caller.
            unsafe { FreeContextBuffer(self.0.pvBuffer) };
        }
    }
}

fn descriptor(buffer: &mut SecBuffer) -> SecBufferDesc {
    SecBufferDesc {
        ulVersion: SECBUFFER_VERSION,
        cBuffers: 1,
        pBuffers: buffer,
    }
}

impl Context for Negotiate {
    fn step(&mut self, challenge: Option<&mut [u8]>) -> R<Step> {
        let mut input = SecBuffer {
            BufferType: SECBUFFER_TOKEN,
            ..SecBuffer::default()
        };
        let mut output = Output(input);
        let input_desc = challenge.map(|bytes| {
            input.cbBuffer = bytes.len() as u32;
            input.pvBuffer = bytes.as_mut_ptr().cast();
            descriptor(&mut input)
        });
        let mut output_desc = descriptor(&mut output.0);
        let context = &raw mut self.context;
        let previous = if self.started {
            context
        } else {
            ptr::null_mut()
        };
        let mut attrs = 0;
        let mut expiry = 0;
        // Buffers and descriptors live through the call. SSPI permits reusing the
        // same context handle as input and output on continuation calls.
        let status = unsafe {
            InitializeSecurityContextW(
                &self.credentials,
                previous,
                self.target.as_ptr(),
                ISC_REQ_ALLOCATE_MEMORY,
                0,
                SECURITY_NATIVE_DREP,
                input_desc.as_ref().map_or(ptr::null(), |desc| desc),
                0,
                context,
                &mut output_desc,
                &mut attrs,
                &mut expiry,
            )
        };
        self.started |= status >= 0;
        let complete = match status {
            SEC_E_OK | SEC_I_COMPLETE_NEEDED => true,
            SEC_I_CONTINUE_NEEDED | SEC_I_COMPLETE_AND_CONTINUE => false,
            _ => return Err(failed()),
        };
        if matches!(status, SEC_I_COMPLETE_NEEDED | SEC_I_COMPLETE_AND_CONTINUE)
            && unsafe { CompleteAuthToken(context, &output_desc) } != SEC_E_OK
        {
            return Err(failed());
        }
        let len = output.0.cbBuffer as usize;
        let token = match len {
            0 => Vec::new(),
            1..=MAX_TOKEN if !output.0.pvBuffer.is_null() => {
                // SSPI owns a readable allocation of cbBuffer bytes until FreeContextBuffer.
                unsafe { slice::from_raw_parts(output.0.pvBuffer.cast::<u8>(), len) }.to_vec()
            }
            _ => return Err(failed()),
        };
        Ok(Step {
            token: Zeroizing::new(token),
            complete,
        })
    }
}

#[cfg(test)]
#[test]
fn acquires_negotiate_credentials_without_network() {
    // Acquire only. InitializeSecurityContextW may contact a domain controller.
    assert!(Negotiate::acquire("MSSQLSvc/localhost:1433").is_ok());
}
