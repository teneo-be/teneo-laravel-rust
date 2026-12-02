//! Standard Webhooks verification.

use std::time::Duration;

use laravel::axum::http::HeaderMap;
use teneo_laravel::Refusal;
use teneo_laravel::signature;
use teneo_laravel::testing::sign;

const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
const ID: &str = "msg_p5jXN8AQM9LWM0D4loKWxJek";
const TIMESTAMP: i64 = 1_614_265_330;
const BODY: &str = r#"{"test": 2432232314}"#;
const SIGNATURE: &str = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";
const TOLERANCE: Duration = Duration::from_secs(300);

fn headers(id: &str, timestamp: &str, signature: &str) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in [
        ("webhook-id", id),
        ("webhook-timestamp", timestamp),
        ("webhook-signature", signature),
    ] {
        if !value.is_empty() {
            map.insert(name, value.parse().unwrap());
        }
    }
    map
}

/// The header value, or `""` when it is missing.
fn value<'a>(map: &'a HeaderMap, name: &str) -> &'a str {
    map.get(name).map_or("", |value| value.to_str().unwrap())
}

fn verify_at(
    secret: &str,
    tolerance: Duration,
    map: &HeaderMap,
    body: &[u8],
    at: i64,
) -> Result<(), Refusal> {
    signature::verify_at(
        value(map, "webhook-id"),
        value(map, "webhook-timestamp"),
        value(map, "webhook-signature"),
        body,
        secret,
        tolerance,
        at,
    )
}

fn verify(secret: &str, tolerance: Duration, map: &HeaderMap, body: &[u8]) -> Result<(), Refusal> {
    signature::verify(
        value(map, "webhook-id"),
        value(map, "webhook-timestamp"),
        value(map, "webhook-signature"),
        body,
        secret,
        tolerance,
    )
}

fn good() -> HeaderMap {
    headers(ID, &TIMESTAMP.to_string(), SIGNATURE)
}

#[test]
fn the_standard_webhooks_vector_signs_and_verifies() {
    assert_eq!(sign(SECRET, ID, TIMESTAMP, BODY), SIGNATURE);
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &good(), BODY.as_bytes(), TIMESTAMP),
        Ok(())
    );
}

#[test]
fn a_secret_without_its_prefix_works_too() {
    let bare = SECRET.strip_prefix("whsec_").unwrap();
    assert_eq!(
        verify_at(bare, TOLERANCE, &good(), BODY.as_bytes(), TIMESTAMP),
        Ok(())
    );
}

#[test]
fn two_signatures_in_one_header_accept_either() {
    let wrong = sign(
        "whsec_d3Jvbmcgc2VjcmV0IHdyb25nIHNlY3JldCE=",
        ID,
        TIMESTAMP,
        BODY,
    );
    for header in [
        format!("{wrong} {SIGNATURE}"),
        format!("{SIGNATURE} {wrong}"),
        format!("v2,AAAA {SIGNATURE}"),
    ] {
        let map = headers(ID, &TIMESTAMP.to_string(), &header);
        assert_eq!(
            verify_at(SECRET, TOLERANCE, &map, BODY.as_bytes(), TIMESTAMP),
            Ok(()),
            "{header}"
        );
    }

    let map = headers(ID, &TIMESTAMP.to_string(), &format!("{wrong} {wrong}"));
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &map, BODY.as_bytes(), TIMESTAMP),
        Err(Refusal::SignatureMismatch)
    );
}

#[test]
fn a_changed_body_id_or_timestamp_is_a_mismatch() {
    let now = TIMESTAMP;
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &good(), b"{\"test\": 1}", now),
        Err(Refusal::SignatureMismatch)
    );
    let other_id = headers("msg_other", &TIMESTAMP.to_string(), SIGNATURE);
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &other_id, BODY.as_bytes(), now),
        Err(Refusal::SignatureMismatch)
    );
    let other_time = headers(ID, &(TIMESTAMP + 1).to_string(), SIGNATURE);
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &other_time, BODY.as_bytes(), now),
        Err(Refusal::SignatureMismatch)
    );
}

#[test]
fn a_signature_that_is_not_base64_is_a_mismatch() {
    let map = headers(ID, &TIMESTAMP.to_string(), "v1,!!!not base64!!!");
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &map, BODY.as_bytes(), TIMESTAMP),
        Err(Refusal::SignatureMismatch)
    );
}

#[test]
fn a_missing_header_is_named() {
    let ts = TIMESTAMP.to_string();
    let cases = [
        (headers("", &ts, SIGNATURE), "webhook-id"),
        (headers(ID, "", SIGNATURE), "webhook-timestamp"),
        (headers(ID, &ts, ""), "webhook-signature"),
    ];
    for (map, name) in cases {
        let refusal = verify_at(SECRET, TOLERANCE, &map, BODY.as_bytes(), TIMESTAMP).unwrap_err();
        assert_eq!(refusal, Refusal::MissingHeader(name));
        assert_eq!(refusal.reason(), "missing_header");
        assert!(refusal.to_string().contains(name));
    }
}

#[test]
fn malformed_headers_are_refused() {
    let map = headers(ID, "yesterday", SIGNATURE);
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &map, BODY.as_bytes(), TIMESTAMP),
        Err(Refusal::MalformedTimestamp)
    );
    for header in ["garbage", "v2,AAAA", "v1", "sha256=abcd"] {
        let map = headers(ID, &TIMESTAMP.to_string(), header);
        assert_eq!(
            verify_at(SECRET, TOLERANCE, &map, BODY.as_bytes(), TIMESTAMP),
            Err(Refusal::MalformedSignature),
            "{header}"
        );
    }
}

#[test]
fn the_tolerance_works_in_both_directions() {
    let at = |now: i64| verify_at(SECRET, TOLERANCE, &good(), BODY.as_bytes(), now);

    assert_eq!(at(TIMESTAMP), Ok(()));
    assert_eq!(at(TIMESTAMP + 300), Ok(()));
    assert_eq!(at(TIMESTAMP - 300), Ok(()));
    assert_eq!(at(TIMESTAMP + 301), Err(Refusal::TimestampOutOfTolerance));
    assert_eq!(at(TIMESTAMP - 301), Err(Refusal::TimestampOutOfTolerance));
    assert_eq!(
        verify_at(
            SECRET,
            Duration::from_secs(5),
            &good(),
            BODY.as_bytes(),
            TIMESTAMP + 6
        ),
        Err(Refusal::TimestampOutOfTolerance)
    );
}

#[test]
fn the_clock_version_refuses_an_old_timestamp() {
    // The vector is from 2021: far outside any tolerance of the real clock.
    assert_eq!(
        verify(SECRET, TOLERANCE, &good(), BODY.as_bytes()),
        Err(Refusal::TimestampOutOfTolerance)
    );
}

#[test]
fn a_secret_that_is_not_a_key_is_refused() {
    for secret in ["", "whsec_", "whsec_!!!", "not a secret"] {
        assert_eq!(
            verify_at(secret, TOLERANCE, &good(), BODY.as_bytes(), TIMESTAMP),
            Err(Refusal::BadSecret),
            "{secret}"
        );
    }
}

#[test]
fn every_reason_has_its_own_code() {
    let all = [
        Refusal::MissingHeader("webhook-id"),
        Refusal::MalformedTimestamp,
        Refusal::MalformedSignature,
        Refusal::TimestampOutOfTolerance,
        Refusal::SignatureMismatch,
        Refusal::BadSecret,
        Refusal::BadBody,
    ];
    let mut codes: Vec<_> = all.iter().map(Refusal::reason).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), all.len());
}

#[test]
fn the_verifier_takes_plain_strings_not_the_framework_header_map() {
    assert_eq!(
        signature::verify_at(
            ID,
            &TIMESTAMP.to_string(),
            SIGNATURE,
            BODY.as_bytes(),
            SECRET,
            TOLERANCE,
            TIMESTAMP
        ),
        Ok(())
    );
    assert_eq!(
        signature::verify_at("", "1", "v1,x", b"", SECRET, TOLERANCE, 1),
        Err(Refusal::MissingHeader("webhook-id"))
    );
}

#[test]
fn a_secret_of_fewer_than_24_bytes_is_bad_but_exactly_24_works() {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    // The vector secret is exactly 24 bytes, and verifies.
    assert_eq!(
        STANDARD.decode(&SECRET["whsec_".len()..]).unwrap().len(),
        24
    );
    assert_eq!(
        verify_at(SECRET, TOLERANCE, &good(), BODY.as_bytes(), TIMESTAMP),
        Ok(())
    );

    for length in [1_usize, 16, 23] {
        let secret = format!("whsec_{}", STANDARD.encode(vec![7_u8; length]));
        assert_eq!(
            verify_at(&secret, TOLERANCE, &good(), BODY.as_bytes(), TIMESTAMP),
            Err(Refusal::BadSecret),
            "{length} bytes"
        );
    }
    let longer = format!("whsec_{}", STANDARD.encode([7_u8; 32]));
    assert_eq!(
        verify_at(&longer, TOLERANCE, &good(), BODY.as_bytes(), TIMESTAMP),
        Err(Refusal::SignatureMismatch)
    );
}
