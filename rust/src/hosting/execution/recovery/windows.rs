//! Windows ACL validation and write-through journal replacement.
#![allow(unsafe_code)]

use std::{
    fs, io,
    mem::offset_of,
    os::windows::{
        ffi::OsStrExt,
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null_mut,
};

use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, EqualSid, GetAclInformation, GetTokenInformation,
        INHERIT_ONLY_ACE, IsValidAcl, IsValidSid, IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSID,
        SECURITY_ATTRIBUTES, SID, TOKEN_QUERY, TOKEN_USER, TokenUser, WinBuiltinAdministratorsSid,
        WinCreatorOwnerRightsSid, WinLocalSystemSid,
    },
    Storage::FileSystem::{
        CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
        MOVEFILE_WRITE_THROUGH, MoveFileExW,
    },
    System::{
        SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

struct LocalAllocation(*mut std::ffi::c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: This pointer came from a Win32 API that allocates with LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

struct UserSid(Vec<usize>);

impl UserSid {
    fn current() -> io::Result<Self> {
        let mut token = null_mut();
        // SAFETY: The output pointer refers to a local HANDLE. The current
        // process pseudo-handle stays valid until the process exits.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: OpenProcessToken returned an owned handle on success.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut size = 0;
        // SAFETY: A null buffer with zero length queries the required size.
        if unsafe {
            GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size)
        } == 0
            && io::Error::last_os_error().raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
        {
            return Err(io::Error::last_os_error());
        }
        let mut words = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        // SAFETY: The buffer is suitably aligned and holds at least size bytes.
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                words.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(words))
    }

    fn as_ptr(&self) -> PSID {
        // SAFETY: The successful TokenUser query initialized this structure,
        // and the SID buffer remains live with self.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    fn as_string(&self) -> io::Result<String> {
        let mut text = null_mut();
        // SAFETY: The SID stays valid throughout the call.
        if unsafe { ConvertSidToStringSidW(self.as_ptr(), &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _allocation = LocalAllocation(text.cast());
        // SAFETY: The API returned a NUL-terminated UTF-16 string.
        let characters = unsafe { (0..).take_while(|&index| *text.add(index) != 0) }.count();
        String::from_utf16(unsafe { std::slice::from_raw_parts(text, characters) })
            .map_err(io::Error::other)
    }
}

pub(super) fn create_private_dir(path: &Path) -> io::Result<()> {
    if path.try_exists()? {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let sid = UserSid::current()?.as_string()?;
    // Protect the DACL from inheritance. The journal and lock inherit it
    // from this directory, with access for this user and Windows administrators.
    create_directory(
        path,
        &format!("O:{sid}D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"),
    )
}

fn create_directory(path: &Path, sddl: &str) -> io::Result<()> {
    let sddl: Vec<_> = sddl.encode_utf16().chain([0]).collect();
    let mut descriptor = null_mut();
    // SAFETY: SDDL is terminated and descriptor is a writable out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let _allocation = LocalAllocation(descriptor);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let wide = wide_path(path)?;
    // SAFETY: The path and security attributes remain live during creation.
    if unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn check_private(path: &Path, metadata: &fs::Metadata) -> io::Result<()> {
    let denied = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Recovery data is not private.",
        )
    };
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(denied());
    }
    let wide = wide_path(path)?;
    let user = UserSid::current()?;
    let (mut owner, mut dacl, mut descriptor) = (null_mut(), null_mut(), null_mut());
    // SAFETY: The path is terminated, and the requested fields have writable
    // out pointers. Owner and ACL pointers borrow the returned descriptor.
    let status = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _allocation = LocalAllocation(descriptor);
    // SAFETY: The nonnull owner and the user's SID are valid security IDs.
    if descriptor.is_null()
        || owner.is_null()
        || dacl.is_null()
        || unsafe { EqualSid(owner, user.as_ptr()) == 0 || IsValidAcl(dacl) == 0 }
    {
        return Err(denied());
    }
    let mut info = ACL_SIZE_INFORMATION::default();
    // SAFETY: dacl belongs to the live descriptor, and info is a correctly sized buffer.
    if unsafe {
        GetAclInformation(
            dacl,
            (&raw mut info).cast(),
            size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: IsValidAcl and GetAclInformation validated this nonnull ACL
    // and reported its occupied length. The descriptor owns the allocation.
    let acl = unsafe { std::slice::from_raw_parts(dacl.cast::<u8>(), info.AclBytesInUse as usize) };
    let mut remaining = acl.get(size_of::<ACL>()..).ok_or_else(denied)?;
    for _ in 0..info.AceCount {
        let Some((ace, tail)) = split_ace(remaining) else {
            return Err(denied());
        };
        remaining = tail;
        let kind = u32::from(ace[0]);
        if kind == ACCESS_DENIED_ACE_TYPE || u32::from(ace[1]) & INHERIT_ONLY_ACE != 0 {
            continue;
        }
        if kind != ACCESS_ALLOWED_ACE_TYPE {
            return Err(denied());
        }
        let sid = ace
            .get(offset_of!(ACCESS_ALLOWED_ACE, SidStart)..)
            .and_then(bounded_sid)
            .ok_or_else(denied)?;
        let sid: PSID = sid.as_ptr().cast_mut().cast();
        // SAFETY: The complete DWORD-aligned SID lies inside the ACE buffer.
        // Win32 validates the SID before any equality checks below.
        let permitted = unsafe {
            IsValidSid(sid) != 0
                && (EqualSid(sid, user.as_ptr()) != 0
                    || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                    || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
                    || IsWellKnownSid(sid, WinCreatorOwnerRightsSid) != 0)
        };
        if !permitted {
            return Err(denied());
        }
    }
    Ok(())
}

fn split_ace(remaining: &[u8]) -> Option<(&[u8], &[u8])> {
    let [_, _, low, high, ..] = remaining else {
        return None;
    };
    let len = usize::from(u16::from_le_bytes([*low, *high]));
    if len < size_of::<ACE_HEADER>() || !len.is_multiple_of(align_of::<u32>()) {
        return None;
    }
    remaining.split_at_checked(len)
}

fn bounded_sid(bytes: &[u8]) -> Option<&[u8]> {
    let count = usize::from(*bytes.get(offset_of!(SID, SubAuthorityCount))?);
    let len = offset_of!(SID, SubAuthority) + count * size_of::<u32>();
    bytes.get(..len)
}

pub(super) fn replace_durably(source: &Path, target: &Path) -> io::Result<()> {
    let source = wide_path(source)?;
    let target = wide_path(target)?;
    // SAFETY: Both paths are live, terminated strings. The source is a synced
    // temporary file in the same directory, so this replaces the name in place.
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            target.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid recovery path.",
        ));
    }
    wide.push(0);
    Ok(wide)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_short_or_unaligned_ace_lengths_and_truncated_sids() {
        assert!(split_ace(&[0, 0, 4]).is_none());
        assert!(split_ace(&[0, 0, 3, 0]).is_none());
        assert!(split_ace(&[0, 0, 8, 0]).is_none());
        assert!(split_ace(&[0, 0, 5, 0, 0]).is_none());
        let (entry, next) = split_ace(&[0, 0, 4, 0, 0]).expect("bounded ACE");
        assert_eq!(entry.len(), 4);
        assert_eq!(next.len(), 1);
        let mut sid = [0; 12];
        sid[1] = 2;
        assert!(bounded_sid(&sid).is_none());
        sid[1] = 1;
        assert_eq!(bounded_sid(&sid), Some(sid.as_slice()));
    }

    #[test]
    fn recovery_acl_allows_inheritance_into_new_files_and_rejects_a_shared_directory() {
        let root = tempfile::tempdir().expect("temporary directory");
        let dir = root.path().join("private");
        create_private_dir(&dir).expect("create private recovery directory");
        let target = dir.join("recovery.json");
        fs::write(&target, b"old").expect("create existing recovery file");
        let source = tempfile::NamedTempFile::new_in(&dir).expect("temporary recovery file");
        fs::write(source.path(), b"new").expect("write replacement data");
        source.as_file().sync_all().expect("sync replacement data");
        replace_durably(&source.into_temp_path(), &target).expect("replace recovery file");
        check_private(
            &target,
            &target.symlink_metadata().expect("replacement metadata"),
        )
        .expect("private replacement ACL");
        assert_eq!(fs::read(target).expect("read replacement data"), b"new");

        let shared = root.path().join("shared");
        let sid = UserSid::current()
            .expect("user SID")
            .as_string()
            .expect("format SID");
        create_directory(
            &shared,
            &format!("O:{sid}D:P(A;OICI;FA;;;{sid})(A;;FR;;;WD)"),
        )
        .expect("create shared directory");
        assert_eq!(
            check_private(
                &shared,
                &shared.symlink_metadata().expect("shared metadata")
            )
            .expect_err("shared directory must be rejected")
            .kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
