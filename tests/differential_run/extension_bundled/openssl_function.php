<?php
// The openssl extension on fixed inputs: ciphers (CBC, GCM with tags,
// IV and key fix-ups), digests, PBKDF2, certificates (parse, export,
// fingerprints, purposes, verification), keys (PEM, passphrases,
// details, signatures, RSA encryption), CSRs, PKCS#12, PKCS#7 and CMS,
// SPKAC, and the warnings and errors of each.
$fixtureDir = __DIR__ . '/openssl_fixture';
$caCert = file_get_contents("$fixtureDir/ca_cert.pem");
$leafCert = file_get_contents("$fixtureDir/leaf_cert.pem");
$leafKey = file_get_contents("$fixtureDir/leaf_key.pem");
$caKey = file_get_contents("$fixtureDir/ca_key.pem");
$encryptedKey = file_get_contents("$fixtureDir/leaf_key_encrypted.pem");
$ecKey = file_get_contents("$fixtureDir/ec_key.pem");
$tempDir = sys_get_temp_dir() . '/nphp_openssl_function_test';
@mkdir($tempDir);

function drainErrors(): void
{
    while (($errorText = openssl_error_string()) !== false) {
        echo "error: $errorText\n";
    }
}

echo "--- extension\n";
var_dump(extension_loaded('openssl'), is_string(OPENSSL_VERSION_TEXT), OPENSSL_VERSION_NUMBER >= 0x30000000);
var_dump(OPENSSL_ALGO_SHA256, OPENSSL_KEYTYPE_EC, OPENSSL_RAW_DATA, PKCS7_DETACHED, OPENSSL_CMS_NOSIGS);
var_dump(in_array('aes-256-gcm', openssl_get_cipher_methods(), true), in_array('AES-256-GCM', openssl_get_cipher_methods(true), true));
var_dump(in_array('sha256', openssl_get_md_methods(), true), in_array('RSA-SHA256', openssl_get_md_methods(true), true));
var_dump(in_array('prime256v1', openssl_get_curve_names(), true));
var_dump(openssl_error_string());

echo "--- ciphers\n";
$key = 'abcdefghijklmnopqrstuvwxyz012345';
$iv = '0123456789abcdef';
foreach (['aes-256-cbc', 'AES-128-CBC', 'aes-128-ctr', 'aes-192-ecb', 'chacha20'] as $cipherName) {
    $ivLength = openssl_cipher_iv_length($cipherName);
    $encrypted = openssl_encrypt('The quick brown fox', $cipherName, $key, 0, substr($iv . $iv, 0, $ivLength));
    var_dump($cipherName, $ivLength, openssl_cipher_key_length($cipherName), $encrypted);
    var_dump(openssl_decrypt($encrypted, $cipherName, $key, 0, substr($iv . $iv, 0, $ivLength)));
}
$raw = openssl_encrypt(str_repeat('x', 32), 'aes-128-cbc', 'short key', OPENSSL_RAW_DATA | OPENSSL_ZERO_PADDING, $iv);
var_dump(bin2hex($raw));
var_dump(openssl_decrypt($raw, 'aes-128-cbc', 'short key', OPENSSL_RAW_DATA | OPENSSL_ZERO_PADDING, $iv));
var_dump(openssl_encrypt('data', 'aes-128-cbc', $key, 0, 'short'));
var_dump(openssl_encrypt('data', 'aes-128-cbc', $key, 0, str_repeat('i', 20)));
var_dump(openssl_encrypt('data', 'aes-128-cbc', $key));
var_dump(openssl_encrypt('data', 'no-such-cipher', $key));
var_dump(openssl_decrypt('!!!not base64', 'aes-128-cbc', $key, 0, $iv));
var_dump(openssl_decrypt(base64_encode('sixteen bytes!!!'), 'aes-128-cbc', $key, 0, $iv));
drainErrors();
var_dump(openssl_cipher_iv_length('no-such-cipher'));
try {
    openssl_cipher_iv_length('');
} catch (ValueError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    openssl_decrypt('x', '', $key);
} catch (ValueError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

echo "--- aead\n";
$nonce = substr($iv, 0, 12);
$sealed = openssl_encrypt('secret message', 'aes-256-gcm', $key, OPENSSL_RAW_DATA, $nonce, $tag, 'header');
var_dump(bin2hex($sealed), bin2hex($tag));
var_dump(openssl_decrypt($sealed, 'aes-256-gcm', $key, OPENSSL_RAW_DATA, $nonce, $tag, 'header'));
var_dump(openssl_decrypt($sealed, 'aes-256-gcm', $key, OPENSSL_RAW_DATA, $nonce, $tag, 'other'));
var_dump(openssl_decrypt($sealed, 'aes-256-gcm', $key, OPENSSL_RAW_DATA, $nonce, str_repeat("\0", 16), 'header'));
$short = openssl_encrypt('secret message', 'aes-128-gcm', $key, 0, $nonce, $shortTag, '', 8);
var_dump($short, bin2hex($shortTag));
var_dump(openssl_encrypt('secret message', 'aes-256-gcm', $key, 0, $nonce));
var_dump(openssl_encrypt('data', 'aes-128-cbc', $key, 0, $iv, $cbcTag), $cbcTag);
var_dump(openssl_decrypt(openssl_encrypt('data', 'aes-128-cbc', $key, 0, $iv), 'aes-128-cbc', $key, 0, $iv, 'tag'));
$ccm = openssl_encrypt('ccm data', 'aes-128-ccm', $key, 0, substr($iv, 0, 7), $ccmTag, 'aad', 12);
var_dump($ccm, bin2hex($ccmTag), openssl_decrypt($ccm, 'aes-128-ccm', $key, 0, substr($iv, 0, 7), $ccmTag, 'aad'));
drainErrors();

echo "--- digests\n";
var_dump(openssl_digest('abc', 'sha256'));
var_dump(bin2hex(openssl_digest('abc', 'SHA1', true)));
var_dump(openssl_digest('abc', 'md5'), openssl_digest('', 'sha512'), openssl_digest('abc', 'sha3-256'));
var_dump(openssl_digest('abc', 'no-such-digest'));
var_dump(bin2hex(openssl_pbkdf2('password', 'salt', 20, 1000)));
var_dump(bin2hex(openssl_pbkdf2('password', 'salt', 32, 4096, 'sha256')));
var_dump(openssl_pbkdf2('password', 'salt', 16, 10, 'no-such-digest'));
try {
    openssl_pbkdf2('password', 'salt', 0, 10);
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}
try {
    openssl_random_pseudo_bytes(0);
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
var_dump(strlen(openssl_random_pseudo_bytes(33, $isStrong)), $isStrong);

echo "--- certificates\n";
$certificate = openssl_x509_read($leafCert);
var_dump($certificate);
$parsed = openssl_x509_parse($certificate);
unset($parsed['purposes']);
var_dump($parsed);
$longNames = openssl_x509_parse($caCert, false);
var_dump($longNames['subject'], $longNames['issuer'], $longNames['validTo'], $longNames['validTo_time_t']);
var_dump(array_map(fn ($purpose) => $purpose[0], openssl_x509_parse($leafCert)['purposes']));
var_dump(openssl_x509_fingerprint($leafCert), openssl_x509_fingerprint($certificate, 'sha256'));
var_dump(bin2hex(openssl_x509_fingerprint($leafCert, 'md5', true)));
var_dump(openssl_x509_fingerprint($leafCert, 'no-such-digest'));
var_dump(openssl_x509_export($certificate, $exported), $exported === $leafCert);
var_dump(openssl_x509_export($caCert, $exportedText, false), str_contains($exportedText, 'Certificate:'), str_ends_with($exportedText, "-----END CERTIFICATE-----\n"));
var_dump(openssl_x509_check_private_key($leafCert, $leafKey), openssl_x509_check_private_key($leafCert, $caKey));
var_dump(openssl_x509_verify($leafCert, $caCert), openssl_x509_verify($leafCert, $leafCert), openssl_x509_verify($caCert, $caCert));
var_dump(openssl_x509_checkpurpose($leafCert, X509_PURPOSE_SSL_SERVER, ["$fixtureDir/ca_cert.pem"]));
var_dump(openssl_x509_checkpurpose($leafCert, X509_PURPOSE_SSL_CLIENT, ["$fixtureDir/ca_cert.pem"]));
var_dump(openssl_x509_checkpurpose($leafCert, X509_PURPOSE_CRL_SIGN, ["$fixtureDir/ca_cert.pem"]));
var_dump(openssl_x509_checkpurpose($leafCert, X509_PURPOSE_SSL_SERVER, [$fixtureDir . '/missing.pem']));
var_dump(openssl_x509_read('not a certificate'), openssl_x509_parse('not a certificate'));
var_dump(openssl_x509_read("file://$fixtureDir/ca_cert.pem") instanceof OpenSSLCertificate);
var_dump(openssl_x509_read("file://$fixtureDir/missing.pem"));
drainErrors();
$derCertificate = base64_decode(implode('', array_slice(explode("\n", trim($caCert)), 1, -1)));
var_dump(openssl_x509_parse($derCertificate)['subject']['CN']);
var_dump(openssl_x509_export_to_file($leafCert, "$tempDir/exported.pem"), file_get_contents("$tempDir/exported.pem") === $leafCert);
try {
    openssl_x509_export_to_file($leafCert, "bad\0path");
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}
try {
    new OpenSSLCertificate();
} catch (Error $error) {
    echo $error->getMessage(), "\n";
}
try {
    clone $certificate;
} catch (Error $error) {
    echo $error->getMessage(), "\n";
}
try {
    serialize($certificate);
} catch (Exception $error) {
    echo $error->getMessage(), "\n";
}

echo "--- keys\n";
$privateKey = openssl_pkey_get_private($leafKey);
var_dump($privateKey);
$details = openssl_pkey_get_details($privateKey);
var_dump($details['bits'], $details['type'], array_keys($details['rsa']), $details['key'] === openssl_pkey_get_details(openssl_pkey_get_public($leafCert))['key']);
var_dump(bin2hex($details['rsa']['e']));
var_dump(openssl_pkey_get_private($encryptedKey) , openssl_pkey_get_private($encryptedKey, 'wrong'));
drainErrors();
var_dump(openssl_pkey_get_private($encryptedKey, 'secret') instanceof OpenSSLAsymmetricKey);
var_dump(openssl_pkey_get_private([$encryptedKey, 'secret']) instanceof OpenSSLAsymmetricKey);
var_dump(openssl_pkey_get_private("file://$fixtureDir/leaf_key.pem") instanceof OpenSSLAsymmetricKey);
var_dump(openssl_pkey_get_public("file://$fixtureDir/leaf_cert.pem") instanceof OpenSSLAsymmetricKey);
var_dump(openssl_pkey_get_public($details['key']) instanceof OpenSSLAsymmetricKey);
var_dump(openssl_get_publickey($certificate) instanceof OpenSSLAsymmetricKey);
var_dump(openssl_pkey_get_public('garbage'), openssl_pkey_get_private('garbage'));
drainErrors();
try {
    openssl_pkey_get_private([$encryptedKey]);
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}
$ecPrivate = openssl_pkey_get_private($ecKey);
$ecDetails = openssl_pkey_get_details($ecPrivate);
var_dump($ecDetails['bits'], $ecDetails['type'], $ecDetails['ec']['curve_name'], $ecDetails['ec']['curve_oid'], strlen($ecDetails['ec']['d']));
var_dump(openssl_pkey_export($privateKey, $exportedKey), str_starts_with($exportedKey, '-----BEGIN PRIVATE KEY-----'));
var_dump(openssl_pkey_export($privateKey, $encryptedExport, 'passphrase'), str_contains($encryptedExport, 'ENCRYPTED'));
var_dump(openssl_pkey_get_details(openssl_pkey_get_private($encryptedExport, 'passphrase'))['key'] === $details['key']);
var_dump(openssl_pkey_export_to_file($leafKey, "$tempDir/key.pem"), file_get_contents("$tempDir/key.pem") === $exportedKey);
var_dump(openssl_pkey_get_private(openssl_pkey_get_public($leafCert)));
var_dump(openssl_pkey_get_public($privateKey));

echo "--- signatures\n";
var_dump(openssl_sign('message', $signature, $leafKey, OPENSSL_ALGO_SHA256), bin2hex($signature));
var_dump(openssl_verify('message', $signature, $leafCert, 'sha256WithRSAEncryption'), openssl_verify('other', $signature, $leafCert, OPENSSL_ALGO_SHA256));
var_dump(openssl_sign('message', $sha1Signature, $privateKey), openssl_verify('message', $sha1Signature, $leafCert));
var_dump(openssl_sign('message', $pssSignature, $leafKey, 'sha256', OPENSSL_PKCS1_PSS_PADDING), strlen($pssSignature));
var_dump(openssl_verify('message', $pssSignature, $leafCert, 'sha256', OPENSSL_PKCS1_PSS_PADDING));
var_dump(openssl_sign('message', $ecSignature, $ecPrivate, OPENSSL_ALGO_SHA256), openssl_verify('message', $ecSignature, openssl_pkey_get_details($ecPrivate)['key'], OPENSSL_ALGO_SHA256));
var_dump(openssl_sign('message', $badSignature, $leafKey, 'no-such-digest'));
var_dump(openssl_verify('message', $signature, $leafCert, 99));
var_dump(openssl_sign('message', $paddedSignature, $ecPrivate, OPENSSL_ALGO_SHA256, OPENSSL_PKCS1_PSS_PADDING));
var_dump(openssl_sign('message', $paddedSignature, $leafKey, OPENSSL_ALGO_SHA256, 99));
var_dump(openssl_sign('message', $publicSignature, openssl_pkey_get_public($leafCert)));
drainErrors();

echo "--- rsa encryption\n";
var_dump(openssl_private_encrypt('to everyone', $privateEncrypted, $leafKey), bin2hex($privateEncrypted));
var_dump(openssl_public_decrypt($privateEncrypted, $publicDecrypted, $leafCert), $publicDecrypted);
var_dump(openssl_public_encrypt('only for you', $publicEncrypted, $leafCert), strlen($publicEncrypted));
var_dump(openssl_private_decrypt($publicEncrypted, $privateDecrypted, $leafKey), $privateDecrypted);
var_dump(openssl_public_encrypt('oaep', $oaepEncrypted, $leafCert, OPENSSL_PKCS1_OAEP_PADDING, 'sha256'));
var_dump(openssl_private_decrypt($oaepEncrypted, $oaepDecrypted, $leafKey, OPENSSL_PKCS1_OAEP_PADDING, 'sha256'), $oaepDecrypted);
var_dump(openssl_private_decrypt($oaepEncrypted, $wrongDecrypted, $leafKey, OPENSSL_PKCS1_OAEP_PADDING));
var_dump(openssl_public_encrypt(str_repeat('x', 300), $tooLong, $leafCert));
var_dump(openssl_public_encrypt('x', $badDigest, $leafCert, OPENSSL_PKCS1_OAEP_PADDING, 'no-such-digest'));
var_dump(openssl_private_encrypt('x', $noKey, 'garbage'));
drainErrors();

echo "--- seal\n";
var_dump(openssl_seal('sealed data', $sealedData, $envelopeKeys, [$leafCert], 'aes-128-cbc', $sealIv));
var_dump(strlen($sealedData), count($envelopeKeys), strlen($sealIv));
var_dump(openssl_open($sealedData, $openedData, $envelopeKeys[0], $leafKey, 'aes-128-cbc', $sealIv), $openedData);
var_dump(openssl_open($sealedData, $openedData, $envelopeKeys[0], $leafKey, 'aes-128-cbc', 'short'));
try {
    openssl_seal('data', $sealedData, $envelopeKeys, [], 'aes-128-cbc');
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}
try {
    openssl_seal('data', $sealedData, $envelopeKeys, [$leafCert], 'aes-128-cbc');
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}
var_dump(openssl_seal('data', $sealedData, $envelopeKeys, ['garbage'], 'aes-128-cbc', $sealIv));
drainErrors();

echo "--- csr\n";
$csrKey = openssl_pkey_get_private($leafKey);
$distinguishedName = ['countryName' => 'VN', 'organizationName' => 'nphp', 'commonName' => 'csr.example.test', 'organizationalUnitName' => ['One', 'Two']];
$csr = openssl_csr_new($distinguishedName, $csrKey, ['digest_alg' => 'sha256']);
var_dump($csr);
var_dump(openssl_csr_get_subject($csr), openssl_csr_get_subject($csr, false));
var_dump(openssl_pkey_get_details(openssl_csr_get_public_key($csr))['key'] === $details['key']);
var_dump(openssl_csr_export($csr, $csrPem), str_starts_with($csrPem, '-----BEGIN CERTIFICATE REQUEST-----'));
var_dump(openssl_csr_get_subject($csrPem)['CN']);
$signed = openssl_csr_sign($csr, $caCert, $caKey, 30, ['digest_alg' => 'sha256'], 4242);
var_dump($signed);
$signedInfo = openssl_x509_parse($signed);
var_dump($signedInfo['subject'], $signedInfo['issuer']['CN'], $signedInfo['serialNumber'], $signedInfo['version'], $signedInfo['signatureTypeSN']);
var_dump($signedInfo['validTo_time_t'] - $signedInfo['validFrom_time_t']);
var_dump(openssl_x509_verify($signed, $caCert));
$selfSigned = openssl_csr_sign($csrPem, null, $csrKey, 1, ['digest_alg' => 'sha384'], 0, 'ABCDEF0123');
var_dump(openssl_x509_parse($selfSigned)['serialNumberHex'], openssl_x509_parse($selfSigned)['signatureTypeLN']);
var_dump(openssl_csr_sign($csr, $caCert, $leafKey, 30));
var_dump(openssl_csr_sign($csr, null, $csrKey, -1));
var_dump(openssl_csr_new(['commonName' => 'x', 'notAName' => 'y'], $csrKey) instanceof OpenSSLCertificateSigningRequest);
var_dump(openssl_csr_get_subject('garbage'));
drainErrors();

echo "--- pkcs12\n";
var_dump(openssl_pkcs12_export($leafCert, $pkcs12, $leafKey, 'p12pass', ['friendly_name' => 'leaf', 'extracerts' => [$caCert]]));
var_dump(openssl_pkcs12_read($pkcs12, $pkcs12Items, 'p12pass'));
var_dump(array_keys($pkcs12Items), $pkcs12Items['cert'] === $leafCert, count($pkcs12Items['extracerts']), $pkcs12Items['extracerts'][0] === $caCert);
var_dump(openssl_pkcs12_read($pkcs12, $pkcs12Items, 'wrong'));
var_dump(openssl_pkcs12_export($leafCert, $pkcs12, $caKey, 'p12pass'));
drainErrors();

echo "--- pkcs7 and cms\n";
file_put_contents("$tempDir/message.txt", "Content-Type: text/plain\n\nhello signed world\n");
var_dump(openssl_pkcs7_sign("$tempDir/message.txt", "$tempDir/signed.msg", $leafCert, $leafKey, ['To' => 'someone@example.test', 'Subject' => 'test']));
var_dump(str_starts_with(file_get_contents("$tempDir/signed.msg"), "To: someone@example.test\nSubject: test\n"));
var_dump(openssl_pkcs7_verify("$tempDir/signed.msg", 0, null, ["$fixtureDir/ca_cert.pem"]));
var_dump(openssl_pkcs7_verify("$tempDir/signed.msg", PKCS7_NOVERIFY, "$tempDir/signers.pem", ["$fixtureDir/ca_cert.pem"]));
var_dump(file_get_contents("$tempDir/signers.pem") === $leafCert);
var_dump(openssl_pkcs7_verify("$tempDir/signed.msg", PKCS7_NOVERIFY));
var_dump(openssl_pkcs7_encrypt("$tempDir/message.txt", "$tempDir/encrypted.msg", $leafCert, ['From' => 'me'], 0, OPENSSL_CIPHER_AES_256_CBC));
var_dump(openssl_pkcs7_decrypt("$tempDir/encrypted.msg", "$tempDir/decrypted.txt", $leafCert, $leafKey), file_get_contents("$tempDir/decrypted.txt"));
var_dump(openssl_pkcs7_decrypt("$tempDir/encrypted.msg", "$tempDir/decrypted.txt", $caCert, $caKey));
var_dump(openssl_pkcs7_sign("$tempDir/message.txt", "$tempDir/p7.msg", $leafCert, $leafKey, null, PKCS7_BINARY));
$p7Pem = "-----BEGIN PKCS7-----\n" . chunk_split(base64_encode(base64_decode(explode("\n\n", file_get_contents("$tempDir/p7.msg"), 2)[1])), 64, "\n") . "-----END PKCS7-----\n";
var_dump(openssl_pkcs7_read($p7Pem, $p7Certificates), count($p7Certificates), $p7Certificates[0] === $leafCert);
var_dump(openssl_cms_sign("$tempDir/message.txt", "$tempDir/cms.pem", $leafCert, $leafKey, null, 0, OPENSSL_ENCODING_PEM));
var_dump(openssl_cms_verify("$tempDir/cms.pem", OPENSSL_CMS_NOVERIFY, null, [], null, "$tempDir/cms_content.txt", null, null, OPENSSL_ENCODING_PEM), file_get_contents("$tempDir/cms_content.txt"));
var_dump(openssl_cms_read(file_get_contents("$tempDir/cms.pem"), $cmsCertificates), count($cmsCertificates));
var_dump(openssl_cms_encrypt("$tempDir/message.txt", "$tempDir/cms_encrypted.der", $leafCert, null, 0, OPENSSL_ENCODING_DER, 'aes-256-gcm'));
var_dump(openssl_cms_decrypt("$tempDir/cms_encrypted.der", "$tempDir/cms_decrypted.txt", $leafCert, $leafKey, OPENSSL_ENCODING_DER), file_get_contents("$tempDir/cms_decrypted.txt"));
var_dump(openssl_cms_sign("$tempDir/message.txt", "$tempDir/cms_detached.msg", $leafCert, $leafKey, null, OPENSSL_CMS_DETACHED));
var_dump(openssl_pkcs7_verify("$tempDir/missing.msg", 0));
try {
    openssl_pkcs7_sign("$tempDir/message.txt\0", "$tempDir/x", $leafCert, $leafKey, null);
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}
drainErrors();

echo "--- spki\n";
$spkac = openssl_spki_new($privateKey, 'challenge text', OPENSSL_ALGO_SHA256);
var_dump(str_starts_with($spkac, 'SPKAC='));
$spkacBody = substr($spkac, 6);
var_dump(openssl_spki_verify($spkacBody), openssl_spki_export_challenge($spkacBody), openssl_spki_export($spkacBody) === $details['key']);
var_dump(openssl_spki_verify(chunk_split($spkacBody, 64, "\r\n")));
var_dump(openssl_spki_verify('AAAA'), openssl_spki_export_challenge(''));
drainErrors();

array_map('unlink', glob("$tempDir/*"));
rmdir($tempDir);
