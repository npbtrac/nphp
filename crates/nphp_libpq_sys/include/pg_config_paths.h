/*
 * nphp's pg_config_paths.h (made by src/port's Makefile in a configured
 * tree), with the paths of Debian's and Ubuntu's libpq, which PHP's
 * pdo_pgsql links there: libpq reads pg_service.conf from SYSCONFDIR.
 */
#define PGBINDIR "/usr/lib/postgresql/18/bin"
#define PGSHAREDIR "/usr/share/postgresql/18"
#define SYSCONFDIR "/etc/postgresql-common"
#define INCLUDEDIR "/usr/include/postgresql"
#define PKGINCLUDEDIR "/usr/include/postgresql"
#define INCLUDEDIRSERVER "/usr/include/postgresql/18/server"
#define LIBDIR "/usr/lib/x86_64-linux-gnu"
#define PKGLIBDIR "/usr/lib/postgresql/18/lib"
#define LOCALEDIR "/usr/share/locale"
#define DOCDIR "/usr/share/doc/postgresql-doc-18"
#define HTMLDIR "/usr/share/doc/postgresql-doc-18"
#define MANDIR "/usr/share/postgresql/18/man"
