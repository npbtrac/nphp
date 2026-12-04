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
