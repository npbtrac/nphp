//! The extensions built into the `nphp` binary. Each is a Cargo feature
//! (`ext-standard`, ...), on by default, that a build can switch off.

use nphp_ext_api::ExtensionModule;

/// The extensions to load, in order: an extension comes after the ones
/// whose classes it builds on.
static EXTENSION_ITEMS: &[&ExtensionModule] = &[
    #[cfg(feature = "ext-core")]
    &nphp_ext_core::CORE_EXTENSION,
    #[cfg(feature = "ext-date")]
    &nphp_ext_date::DATE_EXTENSION,
    #[cfg(feature = "ext-openssl")]
    &nphp_ext_openssl::OPENSSL_EXTENSION,
    #[cfg(feature = "ext-standard")]
    &nphp_ext_standard::STANDARD_EXTENSION,
    #[cfg(feature = "ext-random")]
    &nphp_ext_random::RANDOM_EXTENSION,
    #[cfg(feature = "ext-pcre")]
    &nphp_ext_pcre::PCRE_EXTENSION,
    #[cfg(feature = "ext-mbstring")]
    &nphp_ext_mbstring::MBSTRING_EXTENSION,
    #[cfg(feature = "ext-json")]
    &nphp_ext_json::JSON_EXTENSION,
    #[cfg(feature = "ext-fileinfo")]
    &nphp_ext_fileinfo::FILEINFO_EXTENSION,
    #[cfg(feature = "ext-ctype")]
    &nphp_ext_ctype::CTYPE_EXTENSION,
    #[cfg(feature = "ext-hash")]
    &nphp_ext_hash::HASH_EXTENSION,
    #[cfg(feature = "ext-zlib")]
    &nphp_ext_zlib::ZLIB_EXTENSION,
    #[cfg(feature = "ext-zip")]
    &nphp_ext_zip::ZIP_EXTENSION,
    #[cfg(feature = "ext-gd")]
    &nphp_ext_gd::GD_EXTENSION,
    #[cfg(feature = "ext-exif")]
    &nphp_ext_exif::EXIF_EXTENSION,
    #[cfg(feature = "ext-intl")]
    &nphp_ext_intl::INTL_EXTENSION,
    #[cfg(feature = "ext-ftp")]
    &nphp_ext_ftp::FTP_EXTENSION,
    #[cfg(feature = "ext-iconv")]
    &nphp_ext_iconv::ICONV_EXTENSION,
    #[cfg(feature = "ext-curl")]
    &nphp_ext_curl::CURL_EXTENSION,
    #[cfg(feature = "ext-filter")]
    &nphp_ext_filter::FILTER_EXTENSION,
    #[cfg(feature = "ext-uri")]
    &nphp_ext_uri::URI_EXTENSION,
    #[cfg(feature = "ext-spl")]
    &nphp_ext_spl::SPL_EXTENSION,
    #[cfg(feature = "ext-phar")]
    &nphp_ext_phar::PHAR_EXTENSION,
    #[cfg(feature = "ext-reflection")]
    &nphp_ext_reflection::REFLECTION_EXTENSION,
    #[cfg(feature = "ext-mysqlnd")]
    &nphp_mysqlnd::MYSQLND_EXTENSION,
    #[cfg(feature = "ext-pdo")]
    &nphp_ext_pdo::PDO_EXTENSION,
    #[cfg(feature = "ext-pdo-mysql")]
    &nphp_ext_pdo::PDO_MYSQL_EXTENSION,
    #[cfg(feature = "ext-pdo-pgsql")]
    &nphp_ext_pdo::PDO_PGSQL_EXTENSION,
    #[cfg(feature = "ext-pdo-sqlite")]
    &nphp_ext_pdo::PDO_SQLITE_EXTENSION,
    #[cfg(feature = "ext-mysqli")]
    &nphp_ext_mysqli::MYSQLI_EXTENSION,
    #[cfg(feature = "ext-session")]
    &nphp_ext_session::SESSION_EXTENSION,
    #[cfg(feature = "ext-tokenizer")]
    &nphp_ext_tokenizer::TOKENIZER_EXTENSION,
    #[cfg(feature = "ext-libxml")]
    &nphp_ext_libxml::LIBXML_EXTENSION,
    #[cfg(feature = "ext-dom")]
    &nphp_ext_dom::DOM_EXTENSION,
    #[cfg(feature = "ext-simplexml")]
    &nphp_ext_simplexml::SIMPLEXML_EXTENSION,
    #[cfg(feature = "ext-xsl")]
    &nphp_ext_xsl::XSL_EXTENSION,
    #[cfg(feature = "ext-xmlwriter")]
    &nphp_ext_xmlwriter::XMLWRITER_EXTENSION,
    #[cfg(feature = "ext-xml")]
    &nphp_ext_xml::XML_EXTENSION,
    #[cfg(feature = "ext-opcache")]
    &nphp_ext_opcache::OPCACHE_EXTENSION,
];

pub fn collect_extension_items() -> Vec<&'static ExtensionModule> {
    EXTENSION_ITEMS.to_vec()
}
