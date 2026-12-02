<?php
// The uri extension: Uri\Rfc3986\Uri (uriparser) and Uri\WhatWg\Url
// (lexbor). print_r() shows __debugInfo() without object ids.
function t($label, $callback) { try { $result = $callback(); echo $label, ': '; print_r($result); echo "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; if ($e instanceof Uri\WhatWg\InvalidUrlException) { foreach ($e->errors as $error) { echo '  ', $error->type->name, ' ', var_export($error->failure, true), ' ', $error->context, "\n"; } } } }

$uri = new Uri\Rfc3986\Uri("HTTPS://user:pw@Example.COM:8080/a/../b/%7e?q=1#frag");
t('rfc parts', fn() => [$uri->getScheme(), $uri->getRawScheme(), $uri->getUserInfo(), $uri->getUsername(), $uri->getPassword(), $uri->getHost(), $uri->getRawHost(), $uri->getPort(), $uri->getPath(), $uri->getRawPath(), $uri->getQuery(), $uri->getFragment()]);
t('rfc strings', fn() => [$uri->toString(), $uri->toRawString()]);
t('rfc debug', fn() => $uri);
t('rfc with', fn() => $uri->withScheme("ftp")->withUserInfo(null)->withHost("[::1]")->withPort(21)->withPath("/x%20y")->withQuery(null)->withFragment("f")->toRawString());
t('rfc with path', fn() => $uri->withPath("x y"));
t('rfc remove host', fn() => $uri->withHost(null));
t('rfc port without host', fn() => (new Uri\Rfc3986\Uri("a/b"))->withPort(1));
t('rfc userinfo without host', fn() => (new Uri\Rfc3986\Uri("a/b"))->withUserInfo("u"));
t('rfc bad scheme', fn() => $uri->withScheme("1x"));
t('rfc parse null', fn() => var_export(Uri\Rfc3986\Uri::parse("http://[::1"), true));
t('rfc malformed', fn() => new Uri\Rfc3986\Uri("http://[::1"));
t('rfc port range', fn() => new Uri\Rfc3986\Uri("http://a:99999999999999999999"));
t('rfc relative base', fn() => new Uri\Rfc3986\Uri("x", new Uri\Rfc3986\Uri("y")));
t('rfc resolve', fn() => [(new Uri\Rfc3986\Uri("http://example.com/a/b/c?x"))->resolve("../d")->toString(), (new Uri\Rfc3986\Uri("g;x", new Uri\Rfc3986\Uri("http://a/b/c/d;p?q")))->toString()]);
t('rfc equals', fn() => [$uri->equals(new Uri\Rfc3986\Uri("https://user:pw@example.com:8080/b/~?q=1")), $uri->equals(new Uri\Rfc3986\Uri("https://user:pw@example.com:8080/b/~?q=1"), Uri\UriComparisonMode::IncludeFragment)]);
t('rfc serialize', fn() => [serialize($uri), unserialize(serialize($uri))->toRawString()]);
t('rfc bad unserialize', fn() => unserialize('O:15:"Uri\Rfc3986\Uri":2:{i:0;a:1:{s:3:"uri";s:2:"[[";}i:1;a:0:{}}'));
t('rfc constructed twice', fn() => $uri->__construct("http://b"));
t('rfc clone', fn() => (clone $uri)->toRawString());

$url = Uri\WhatWg\Url::parse(" HTTPS://EXAMPLE.com:443/a/./b\\c?x y#z\t", null, $errors);
t('url parts', fn() => [$url->getScheme(), $url->getUsername(), $url->getAsciiHost(), $url->getUnicodeHost(), $url->getPort(), $url->getPath(), $url->getQuery(), $url->getFragment()]);
t('url soft errors', fn() => array_map(fn ($error) => [$error->type->name, $error->failure, $error->context], $errors));
t('url debug', fn() => $url);
t('url idna', fn() => [($idna = new Uri\WhatWg\Url("https://xn--mnchen-3ya.de/ä?ö#ü"))->toAsciiString(), $idna->toUnicodeString(), $idna->getUnicodeHost(), $idna->getAsciiHost()]);
t('url with', fn() => $url->withScheme("http")->withUsername("u")->withPassword("p")->withHost("b.example")->withPort(8080)->withPath("/x y")->withQuery("q=1")->withFragment(null)->toAsciiString());
t('url bad host', fn() => $url->withHost("a b"));
t('url bad port', fn() => $url->withPort(99999));
t('url invalid', fn() => new Uri\WhatWg\Url("http://exa mple.com"));
t('url no scheme', fn() => new Uri\WhatWg\Url("/relative"));
t('url parse failure errors', function () { $result = Uri\WhatWg\Url::parse("http://[::1", null, $failures); return [var_export($result, true), count($failures), $failures[0]->type->name]; });
t('url resolve', function () { $resolved = (new Uri\WhatWg\Url("https://example.com/a/b"))->resolve("..\\c", $soft); return [$resolved->toAsciiString(), count($soft)]; });
t('url equals', fn() => [$url->equals(new Uri\WhatWg\Url("https://example.com/a/b/c?x%20y")), $url->equals(new Uri\WhatWg\Url("https://example.com/a/b/c?x%20y"), Uri\UriComparisonMode::IncludeFragment)]);
t('url serialize', fn() => [serialize($url), unserialize(serialize($url))->toAsciiString()]);
t('validation error', fn() => new Uri\WhatWg\UrlValidationError("ctx", Uri\WhatWg\UrlValidationErrorType::HostMissing, true));
t('exception', fn() => [($exception = new Uri\WhatWg\InvalidUrlException("m", [new Uri\WhatWg\UrlValidationError("c", Uri\WhatWg\UrlValidationErrorType::PortInvalid, false)], 5))->getMessage(), $exception->getCode(), count($exception->errors), (new Uri\WhatWg\InvalidUrlException())->errors]);
t('exception bad list', fn() => new Uri\WhatWg\InvalidUrlException("m", [1 => new Uri\WhatWg\UrlValidationError("c", Uri\WhatWg\UrlValidationErrorType::PortInvalid, false)]));
t('hierarchy', fn() => [new Uri\WhatWg\InvalidUrlException() instanceof Uri\InvalidUriException, new Uri\InvalidUriException() instanceof Uri\UriException, new Uri\UriError() instanceof Error]);
