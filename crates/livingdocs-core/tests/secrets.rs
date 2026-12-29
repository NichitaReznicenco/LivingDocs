use livingdocs_core::secrets::redact;

const MARKER: &str = "[строка вырезана: похожа на секрет]";

/// Token-shaped values are assembled at run time so the repository holds no secret literals.
fn secret_lines() -> Vec<String> {
    vec![
        format!("токен: ghp_{}", "A1b2".repeat(9)),
        format!("PAT github_pat_{}_{}", "1A".repeat(11), "z".repeat(59)),
        format!("ключ {}{}", "AKIA", "IOSFODNN7EXAMPLE"),
        format!("slack xoxb-{}-{}", "1234567890", "abcdefghijkl"),
        format!("openai sk-{}", "x".repeat(32)),
        format!("anthropic sk-ant-api03-{}", "y".repeat(40)),
        format!("google AIza{}", "B".repeat(35)),
        format!(
            "jwt eyJ{}.eyJ{}.{}",
            "h".repeat(20),
            "p".repeat(20),
            "s".repeat(20)
        ),
        format!("Authorization: Bearer {}", "t".repeat(24)),
        "DATABASE_URL=postgres://admin:hunter2@db.local:5432/app".to_string(),
        format!("API_KEY={}", "k".repeat(20)),
        format!("password: \"{}\"", "p4ss".repeat(5)),
        format!("private_key = {}", "0123456789abcdef".repeat(2)),
        format!("ENCRYPTION_KEY={}", "e".repeat(24)),
        format!("client_secret: \"{}\"", "c".repeat(20)),
        format!("export GITHUB_TOKEN={}", "g".repeat(20)),
    ]
}

#[test]
fn each_token_shaped_line_is_replaced_by_the_marker_and_neighbours_stay() {
    for line in secret_lines() {
        let text = format!("до\n{line}\nпосле\n");

        assert_eq!(
            redact(&text),
            format!("до\n{MARKER}\nпосле\n"),
            "line: {line}"
        );
    }
}

#[test]
fn short_credentials_after_a_password_or_secret_name_are_redacted() {
    let lines = [
        "Password=Secr3t!",
        r#"  "password": "hunter2","#,
        "Server=db;User Id=sa;Password=yourStrong(!)Pass;",
        r#"  "Default": "Server=db;User Id=sa;Password=yourStrong(!)Pass""#,
        "Data Source=srv;Uid=app;Pwd=abc123;",
        "DB_PASSWORD=qwerty",
        "  password: hunter2",
        "client_secret = 'tiny'",
        r#"let password = "hunter2";"#,
        "https://example.com/login?user=bob&password=hunter2&next=/",
    ];

    for line in lines {
        let text = format!("до\n{line}\nпосле\n");

        assert_eq!(
            redact(&text),
            format!("до\n{MARKER}\nпосле\n"),
            "line: {line}"
        );
    }
}

#[test]
fn a_password_of_letters_alone_is_redacted_wherever_it_is_a_value() {
    let lines = [
        "password: qwerty",
        "  db_password: qwerty  # временный",
        "password = qwerty",
        "Password= qwerty",
        "secret: Correcthorse",
        "pass: qwerty1",
        "pass: qwerty",
        "db_pass=qwerty",
        "SMTP_PASS=qwerty1",
        "smtpPass = 'qwerty'",
        "mail.pass = qwerty",
        "password = hunter2",
        "DB_PASS = qwerty1",
        "Password= hunter2",
        "password = correct-horse!7 ; старый",
        "password: password",
        "password = password",
        "password: mypassword",
        "password = password1",
        "password = hunter2(!)",
        "password = a(b)c",
        "password = p<9]x=1",
        "password = SuperLongPassword2024(!)",
        "secret = SuperLongPassphrase(x)",
        "password = hunter2;",
        "password = hunter2,",
        "Password = qwerty;",
        "password = hunter(2)",
        "password = %Secr3t!%",
        "password = <Xk92!>",
        "password = ${Xk92!}",
        "password = Xk92!(",
        "password = \"hunter2",
        "password = =hunter2",
    ];

    for line in lines {
        let text = format!("до\n{line}\nпосле\n");

        assert_eq!(
            redact(&text),
            format!("до\n{MARKER}\nпосле\n"),
            "line: {line}"
        );
    }
}

#[test]
fn a_type_or_a_placeholder_after_a_password_name_is_left_alone() {
    let text = "password: string\n\
                password: required\n\
                password = null\n\
                secret: true\n\
                pass: yes\n\
                self.password = password\n\
                password = user.password\n\
                password = getpass.getpass()\n\
                password = ${DB_PASSWORD}\n\
                password = <введите свой>\n\
                password = {{ db_password }}\n\
                password = {\n\
                secret =>value\n\
                password ==other\n\
                password = %DB_PASSWORD%\n\
                password = ${DB_PASSWORD:-}\n\
                this.password = password;\n\
                password = null,\n\
                password = user.pass_of(id);\n\
                password = readPassword(\n\
                Password = user.Password;\n\
                password: SecretStr\n\
                client_secret: SecretString\n\
                compass: north\n\
                bypass: allowed\n\
                All tests pass: see the log.\n";

    assert_eq!(redact(text), text);
}

#[test]
fn a_rule_about_passwords_stays_for_the_analysis_to_compare() {
    let text = "public const int PasswordMaxLength = 256;\n\
                private const int DefaultPasswordChangeAttempts = 5;\n\
                password_min_length = 12\n\
                const SECRET_TTL_SECONDS = 3_600;\n";

    assert_eq!(redact(text), text);
    for pin in [
        "password_2 = 1234;",
        "db_password = 1234",
        "secret = 90210;",
        "secret_message = 90210",
        "passwordStorage = 12345678",
        "password_account = 83920174",
    ] {
        assert_eq!(redact(pin), MARKER, "line: {pin}");
    }
}

#[test]
fn a_call_after_a_key_or_a_token_is_code_not_a_secret() {
    let text = "let failure_key = self.failure_key(key.clone());\n\
                let token = cancellation_token_source();\n\
                const cacheKey = buildProjectCacheKey(root);\n\
                let key = project_registry::registry_key_of::<Project>(&root);\n\
                let failure_key = self.failure_key_of_project(\n\
                cacheKey = keyOfTheWholeProject(root, files[0], (a) => a.id).trim();\n\
                var secretKey = await provider.LoadSecretKeyAsync(ct);\n";

    assert_eq!(redact(text), text);
}

#[test]
fn a_long_value_after_a_key_or_a_token_is_still_redacted_beside_a_call() {
    let value = "k".repeat(20);
    let lines = [
        format!("api_key = {value}"),
        format!("let key = {value}; let other_key = self.failure_key_of(root);"),
        format!("let other_key = self.failure_key_of(root); let key = \"{value}\";"),
        format!("token: \"{value}\" (старый)"),
        format!("connect(token={value})"),
        r#"var key = Encoding.UTF8.GetBytes("my-signing-key");"#.to_string(),
        "const key = crypto.createSecretKey('c2lnbmluZw');".to_string(),
        "const token = signedTokenOfService(`tiny`);".to_string(),
        "API_KEY=abcdefghijklmnop1234(x9".to_string(),
        "API_KEY=abcdefghijklmnop1234(x9)".to_string(),
        "api_key = abcdefghijklmnopqrst(x!9)".to_string(),
        "api_key = abcdefghijklmnopqrst(x9)Zz".to_string(),
    ];

    for line in lines {
        let text = format!("до\n{line}\nпосле\n");

        assert_eq!(
            redact(&text),
            format!("до\n{MARKER}\nпосле\n"),
            "line: {line}"
        );
    }
}

#[test]
fn code_and_prose_that_only_mention_passwords_are_left_alone() {
    let text = "Пароль от базы в чат не пишем: password хранится в vault.\n\
                Set the password: use the system keychain.\n\
                ## Password reset\n\
                pub password: String,\n\
                \x20   password: string;\n\
                fn connect(password: &str) -> Result<()> {\n\
                \x20   password=password,\n\
                \x20   password: SecretStr\n\
                \x20 \"passwordMinLength\": 8,\n\
                \x20 \"hasSecret\": true,\n\
                \x20 \"password\": \"\",\n\
                \x20 \"password\": \"Введите пароль\",\n";

    assert_eq!(redact(text), text);
}

#[test]
fn private_key_block_becomes_a_single_marker() {
    let text = "до\n\
                -----BEGIN OPENSSH PRIVATE KEY-----\n\
                b3BlbnNzaC1rZXktdjEAAAAA\n\
                AAAAAAAABAAAAMwAAAAtzc2gtZW\n\
                -----END OPENSSH PRIVATE KEY-----\n\
                после\n";

    assert_eq!(redact(text), format!("до\n{MARKER}\nпосле\n"));
}

#[test]
fn unterminated_private_key_drops_everything_after_it() {
    let text = "до\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nещё\n";

    assert_eq!(redact(text), format!("до\n{MARKER}\n"));
}

#[test]
fn crlf_line_endings_survive_redaction() {
    let text = format!("до\r\nAPI_KEY={}\r\nпосле\r\n", "k".repeat(20));

    assert_eq!(redact(&text), format!("до\r\n{MARKER}\r\nпосле\r\n"));
}

#[test]
fn prose_about_tokens_and_hashes_is_left_alone() {
    let text = "Токен (token) хранится в Git Credential Manager; password в чат не пишем.\n\
                sk-ключи и API_KEY лежат в vault.\n\
                TEST_SLOT_BYPASS=1 — только по просьбе.\n\
                Коммит f27ae44, полный 0123456789abcdef0123456789abcdef01234567.\n\
                См. https://github.com/NichitaReznicenco/LivingDocs/issues/4\n\
                task-0123456789abcdefghijklmn\n";

    assert_eq!(redact(text), text);
}
