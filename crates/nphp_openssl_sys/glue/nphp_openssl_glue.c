/*
 * What Rust can't reach through OpenSSL's functions alone: fields of
 * public structures, stack-allocated contexts, and the code around them
 * that php-src's ext/openssl (PHP 8.5.13, openssl_backend_common.c and
 * openssl.c) runs on them, kept as php-src writes it.
 */

#include <openssl/bio.h>
#include <openssl/conf.h>
#include <openssl/pkcs7.h>
#include <openssl/x509.h>
#include <openssl/x509v3.h>

/* php-src's openssl_x509v3_subjectAltName() (CVE-2013-4073): 0 when the
 * names were written to bio, -1 when the extension can't be decoded. */
int nphp_openssl_print_subject_alt_name(BIO *bio, X509_EXTENSION *extension)
{
	GENERAL_NAMES *names;
	const X509V3_EXT_METHOD *method = NULL;
	const ASN1_OCTET_STRING *extension_data;
	long i, length, num;
	const unsigned char *p;

	method = X509V3_EXT_get(extension);
	if (method == NULL) {
		return -1;
	}

	extension_data = X509_EXTENSION_get_data(extension);
	p = ASN1_STRING_get0_data(extension_data);
	length = ASN1_STRING_length(extension_data);
	if (method->it) {
		names = (GENERAL_NAMES *) (ASN1_item_d2i(NULL, &p, length,
			ASN1_ITEM_ptr(method->it)));
	} else {
		names = (GENERAL_NAMES *) (method->d2i(NULL, &p, length));
	}
	if (names == NULL) {
		return -1;
	}

	num = sk_GENERAL_NAME_num(names);
	for (i = 0; i < num; i++) {
		GENERAL_NAME *name;
		ASN1_STRING *as;
		name = sk_GENERAL_NAME_value(names, i);
		switch (name->type) {
			case GEN_EMAIL:
				BIO_puts(bio, "email:");
				as = name->d.rfc822Name;
				BIO_write(bio, ASN1_STRING_get0_data(as), ASN1_STRING_length(as));
				break;
			case GEN_DNS:
				BIO_puts(bio, "DNS:");
				as = name->d.dNSName;
				BIO_write(bio, ASN1_STRING_get0_data(as), ASN1_STRING_length(as));
				break;
			case GEN_URI:
				BIO_puts(bio, "URI:");
				as = name->d.uniformResourceIdentifier;
				BIO_write(bio, ASN1_STRING_get0_data(as), ASN1_STRING_length(as));
				break;
			default:
				GENERAL_NAME_print(bio, name);
		}
		if (i < (num - 1)) {
			BIO_puts(bio, ", ");
		}
	}
	sk_GENERAL_NAME_pop_free(names, GENERAL_NAME_free);

	return 0;
}

/* spki->spkac->challenge */
ASN1_IA5STRING *nphp_openssl_get_spki_challenge(NETSCAPE_SPKI *spki)
{
	return spki->spkac->challenge;
}

/* spki->spkac->pubkey */
X509_PUBKEY *nphp_openssl_get_spki_pubkey(NETSCAPE_SPKI *spki)
{
	return spki->spkac->pubkey;
}

/* The certificates openssl_pkcs7_read() lists: those of a signed or
 * signed-and-enveloped PKCS7, NULL otherwise (owned by p7). */
STACK_OF(X509) *nphp_openssl_get_pkcs7_certs(PKCS7 *p7)
{
	switch (OBJ_obj2nid(p7->type)) {
		case NID_pkcs7_signed:
			return p7->d.sign != NULL ? p7->d.sign->cert : NULL;
		case NID_pkcs7_signedAndEnveloped:
			return p7->d.signed_and_enveloped != NULL ? p7->d.signed_and_enveloped->cert : NULL;
		default:
			return NULL;
	}
}

/* The CRLs of the same (owned by p7). */
STACK_OF(X509_CRL) *nphp_openssl_get_pkcs7_crls(PKCS7 *p7)
{
	switch (OBJ_obj2nid(p7->type)) {
		case NID_pkcs7_signed:
			return p7->d.sign != NULL ? p7->d.sign->crl : NULL;
		case NID_pkcs7_signedAndEnveloped:
			return p7->d.signed_and_enveloped != NULL ? p7->d.signed_and_enveloped->crl : NULL;
		default:
			return NULL;
	}
}

/* The certificates of a PEM file's items, taken out as
 * php_openssl_load_all_certs_from_file() does (frees sk). */
STACK_OF(X509) *nphp_openssl_take_info_certs(STACK_OF(X509_INFO) *sk)
{
	STACK_OF(X509) *stack;
	X509_INFO *xi;

	if (!(stack = sk_X509_new_reserve(NULL, sk_X509_INFO_num(sk)))) {
		sk_X509_INFO_pop_free(sk, X509_INFO_free);
		return NULL;
	}
	while (sk_X509_INFO_num(sk)) {
		xi = sk_X509_INFO_shift(sk);
		if (xi->x509 != NULL) {
			sk_X509_push(stack, xi->x509);
			xi->x509 = NULL;
		}
		X509_INFO_free(xi);
	}
	sk_X509_INFO_free(sk);
	return stack;
}

/* php_openssl_config_check_syntax(): 1 when the extension section loads. */
int nphp_openssl_check_extension_section(CONF *config, const char *section)
{
	X509V3_CTX ctx;

	X509V3_set_ctx_test(&ctx);
	X509V3_set_nconf(&ctx, config);
	return X509V3_EXT_add_nconf(config, &ctx, (char *) section, NULL);
}

/* openssl_csr_sign()'s x509_extensions. */
int nphp_openssl_add_certificate_extensions(CONF *config, const char *section,
		X509 *issuer, X509 *subject, X509_REQ *req)
{
	X509V3_CTX ctx;

	X509V3_set_ctx(&ctx, issuer, subject, req, NULL, 0);
	X509V3_set_nconf(&ctx, config);
	return X509V3_EXT_add_nconf(config, &ctx, (char *) section, subject);
}

/* openssl_csr_new()'s req_extensions. */
int nphp_openssl_add_request_extensions(CONF *config, const char *section, X509_REQ *req)
{
	X509V3_CTX ctx;

	X509V3_set_ctx(&ctx, NULL, NULL, req, NULL, 0);
	X509V3_set_nconf(&ctx, config);
	return X509V3_EXT_REQ_add_nconf(config, &ctx, (char *) section, req);
}

/*
 * The TLS client of pdo_mysql: what php-src's ext/openssl/xp_ssl.c (the
 * "ssl" stream transport mysqlnd turns on) does with OpenSSL's macros and
 * structures, kept as php-src writes it.
 */

#include <arpa/inet.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include <openssl/ssl.h>

/* OPENSSL_DEFAULT_STREAM_VERIFY_DEPTH */
#define NPHP_OPENSSL_VERIFY_DEPTH 9

/* xp_ssl.c's verify_callback() without the context options mysqlnd never
 * sets: a chain deeper than the default depth fails. */
static int nphp_openssl_check_verify_depth(int preverify_ok, X509_STORE_CTX *ctx)
{
	int ret = preverify_ok;
	int depth = X509_STORE_CTX_get_error_depth(ctx);

	if (depth > NPHP_OPENSSL_VERIFY_DEPTH) {
		ret = 0;
		X509_STORE_CTX_set_error(ctx, X509_V_ERR_CERT_CHAIN_TOO_LONG);
	}
	return ret;
}

/* SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, verify_callback). */
void nphp_openssl_require_peer_verification(SSL_CTX *ctx)
{
	SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, nphp_openssl_check_verify_depth);
}

/* SSL_CTX_set_min_proto_version() and SSL_CTX_set_max_proto_version(),
 * which are macros. */
int nphp_openssl_set_proto_versions(SSL_CTX *ctx, int min_version, int max_version)
{
	return SSL_CTX_set_min_proto_version(ctx, min_version)
		&& SSL_CTX_set_max_proto_version(ctx, max_version);
}

/* SSL_set_tlsext_host_name(), a macro. */
int nphp_openssl_set_server_name(SSL *ssl, const char *server_name)
{
	return (int) SSL_set_tlsext_host_name(ssl, server_name);
}

#define NPHP_EXPAND_IPV6_ADDRESS(_str, _bytes) \
	do { \
		snprintf(_str, 40, "%X:%X:%X:%X:%X:%X:%X:%X", \
			_bytes[0] << 8 | _bytes[1], \
			_bytes[2] << 8 | _bytes[3], \
			_bytes[4] << 8 | _bytes[5], \
			_bytes[6] << 8 | _bytes[7], \
			_bytes[8] << 8 | _bytes[9], \
			_bytes[10] << 8 | _bytes[11], \
			_bytes[12] << 8 | _bytes[13], \
			_bytes[14] << 8 | _bytes[15] \
		); \
	} while(0)

/* php_openssl_matches_wildcard_name() */
static int nphp_openssl_matches_wildcard_name(const char *subjectname, const char *certname)
{
	const char *wildcard = NULL;
	size_t prefix_len, suffix_len, subject_len;

	if (strcasecmp(subjectname, certname) == 0) {
		return 1;
	}

	/* wildcard, if present, must only be present in the left-most component */
	if (!(wildcard = strchr(certname, '*')) || memchr(certname, '.', wildcard - certname)) {
		return 0;
	}

	/* 1) prefix, if not empty, must match subject */
	prefix_len = wildcard - certname;
	if (prefix_len && strncasecmp(subjectname, certname, prefix_len) != 0) {
		return 0;
	}

	suffix_len = strlen(wildcard + 1);
	subject_len = strlen(subjectname);
	if (suffix_len + prefix_len <= subject_len) {
		/* 2) suffix must match
		 * 3) no . between prefix and suffix
		 **/
		return strcasecmp(wildcard + 1, subjectname + subject_len - suffix_len) == 0 &&
			memchr(subjectname + prefix_len, '.', subject_len - suffix_len - prefix_len) == NULL;
	}

	return 0;
}

/* php_openssl_matches_san_list() */
static int nphp_openssl_matches_san_list(X509 *peer, const char *subject_name, int *has_service_id)
{
	int i, len;
	unsigned char *cert_name = NULL;
	char ipbuffer[64];

	GENERAL_NAMES *alt_names = X509_get_ext_d2i(peer, NID_subject_alt_name, 0, 0);
	int alt_name_count = sk_GENERAL_NAME_num(alt_names);

	/* detect if subject name is an IPv6 address and expand once if required */
	char subject_name_ipv6_expanded[40];
	unsigned char ipv6[16];
	int subject_name_is_ipv6 = 0;
	subject_name_ipv6_expanded[0] = 0;

	*has_service_id = 0;

	if (inet_pton(AF_INET6, subject_name, &ipv6)) {
		NPHP_EXPAND_IPV6_ADDRESS(subject_name_ipv6_expanded, ipv6);
		subject_name_is_ipv6 = 1;
	}

	for (i = 0; i < alt_name_count; i++) {
		GENERAL_NAME *san = sk_GENERAL_NAME_value(alt_names, i);

		if (san->type == GEN_DNS) {
			*has_service_id = 1;

			if (ASN1_STRING_to_UTF8(&cert_name, san->d.dNSName) < 0) {
				continue;
			}
			if (ASN1_STRING_length(san->d.dNSName) != (int) strlen((const char*)cert_name)) {
				OPENSSL_free(cert_name);
				/* prevent null-byte poisoning*/
				continue;
			}

			/* accommodate valid FQDN entries ending in "." */
			len = strlen((const char*)cert_name);
			if (len && strcmp((const char *)&cert_name[len-1], ".") == 0) {
				cert_name[len-1] = '\0';
			}

			if (nphp_openssl_matches_wildcard_name(subject_name, (const char *)cert_name)) {
				OPENSSL_free(cert_name);
				sk_GENERAL_NAME_pop_free(alt_names, GENERAL_NAME_free);

				return 1;
			}
			OPENSSL_free(cert_name);
		} else if (san->type == GEN_IPADD) {
			if (ASN1_STRING_length(san->d.iPAddress) == 4) {
				snprintf(ipbuffer, sizeof(ipbuffer), "%d.%d.%d.%d",
					ASN1_STRING_get0_data(san->d.iPAddress)[0],
					ASN1_STRING_get0_data(san->d.iPAddress)[1],
					ASN1_STRING_get0_data(san->d.iPAddress)[2],
					ASN1_STRING_get0_data(san->d.iPAddress)[3]
				);
				if (strcasecmp(subject_name, (const char*)ipbuffer) == 0) {
					sk_GENERAL_NAME_pop_free(alt_names, GENERAL_NAME_free);

					return 1;
				}
			} else if (ASN1_STRING_length(san->d.ip) == 16 && subject_name_is_ipv6) {
				ipbuffer[0] = 0;
				NPHP_EXPAND_IPV6_ADDRESS(ipbuffer, ASN1_STRING_get0_data(san->d.iPAddress));
				if (strcasecmp((const char*)subject_name_ipv6_expanded, (const char*)ipbuffer) == 0) {
					sk_GENERAL_NAME_pop_free(alt_names, GENERAL_NAME_free);

					return 1;
				}
			}
		} else if (san->type == GEN_URI) {
			*has_service_id = 1;
		} else if (san->type == GEN_OTHERNAME) {
			char oid[32];

			/* SRV-ID, matched by OID because NID_SRVName needs OpenSSL 3.0 */
			if (OBJ_obj2txt(oid, sizeof(oid), san->d.otherName->type_id, 1) > 0
					&& strcmp(oid, "1.3.6.1.5.5.7.8.7") == 0) {
				*has_service_id = 1;
			}
		}
	}

	sk_GENERAL_NAME_pop_free(alt_names, GENERAL_NAME_free);

	return 0;
}

/* php_openssl_matches_common_name(), without its warnings (PDO's
 * connection doesn't show them). */
static int nphp_openssl_matches_common_name(X509 *peer, const char *subject_name)
{
	unsigned char *cert_name = NULL;
	const X509_NAME *name;
	const X509_NAME_ENTRY *name_entry;
	const ASN1_STRING *name_asn1;
	int is_match = 0;
	int name_index;
	int cert_name_len;

	name = X509_get_subject_name(peer);
	name_index = X509_NAME_get_index_by_NID(name, NID_commonName, -1);
	if (name_index == -1) {
		return 0;
	}

	name_entry = X509_NAME_get_entry(name, name_index);
	if (name_entry == NULL) {
		return 0;
	}

	name_asn1 = X509_NAME_ENTRY_get_data(name_entry);
	cert_name_len = ASN1_STRING_length(name_asn1);
	cert_name = (unsigned char *) OPENSSL_strndup((const char *) ASN1_STRING_get0_data(name_asn1), cert_name_len);
	if (cert_name == NULL) {
		return 0;
	}

	if ((size_t)cert_name_len == strlen((const char *)cert_name)
			&& nphp_openssl_matches_wildcard_name(subject_name, (const char *)cert_name)) {
		is_match = 1;
	}

	OPENSSL_free(cert_name);

	return is_match;
}

/* The peer name check of php_openssl_apply_peer_verification_policy(): 1
 * when the certificate is for peer_name. */
int nphp_openssl_check_peer_name(X509 *peer, const char *peer_name)
{
	int has_service_id = 0;

	if (nphp_openssl_matches_san_list(peer, peer_name, &has_service_id)) {
		return 1;
	} else if (has_service_id) {
		/* CN must be ignored if the certificate presents a service identity. */
		return 0;
	}
	return nphp_openssl_matches_common_name(peer, peer_name);
}
