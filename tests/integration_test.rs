// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use systemd_coredump::parse_list;

#[test]
fn parse_list_parses_coredumpctl_rows() {
    // Arrange
    let out = "TIME PID UID GID SIG COREFILE EXE\nMon 2026-12-19 00:00:00 UTC 1234 1000 1000 SIGSEGV present /usr/bin/sigma-test\n";

    // Act
    let dumps = parse_list(out);

    // Assert
    assert_eq!(dumps.len(), 1);
    assert_eq!(dumps[0].pid, 1234);
}
