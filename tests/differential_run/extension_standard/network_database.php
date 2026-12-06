<?php
// getprotobyname(), getprotobynumber(), getservbyname() and
// getservbyport() read /etc/protocols and /etc/services through the C
// library; the host name and address functions refuse NUL bytes as
// php-src's path parameters do.

function show_call(string $callLabel, callable $testCallback): void
{
    try {
        $callResult = $testCallback();
        echo $callLabel, ': ', var_export($callResult, true), "\n";
    } catch (Throwable $thrownError) {
        echo $callLabel, ': ', get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
    }
}

show_call('tcp', fn() => getprotobyname('tcp'));
show_call('udp', fn() => getprotobyname('udp'));
show_call('unknown protocol', fn() => getprotobyname('no-such-protocol'));
show_call('empty protocol', fn() => getprotobyname(''));
show_call('protocol 6', fn() => getprotobynumber(6));
show_call('protocol 17', fn() => getprotobynumber(17));
show_call('protocol 999', fn() => getprotobynumber(999));
show_call('protocol -1', fn() => getprotobynumber(-1));
show_call('protocol big', fn() => getprotobynumber(PHP_INT_MAX));
show_call('http', fn() => getservbyname('http', 'tcp'));
show_call('domain udp', fn() => getservbyname('domain', 'udp'));
show_call('unknown service', fn() => getservbyname('no-such-service', 'tcp'));
show_call('bad protocol', fn() => getservbyname('http', 'nope'));
show_call('port 80', fn() => getservbyport(80, 'tcp'));
show_call('port 53', fn() => getservbyport(53, 'udp'));
show_call('port 65616', fn() => getservbyport(65536 + 80, 'tcp'));
show_call('port 0', fn() => getservbyport(0, 'tcp'));

// NUL bytes.
show_call('getprotobyname nul', fn() => getprotobyname("tcp\0"));
show_call('getservbyname nul', fn() => getservbyname("http\0", 'tcp'));
show_call('getservbyname protocol nul', fn() => getservbyname('http', "tcp\0"));
show_call('getservbyport nul', fn() => getservbyport(80, "tcp\0"));
show_call('inet_pton nul', fn() => inet_pton("127.0.0.1\0"));
show_call('ip2long nul', fn() => ip2long("127.0.0.1\0"));
show_call('gethostbyname nul', fn() => gethostbyname("localhost\0.example.com"));
show_call('gethostbynamel nul', fn() => gethostbynamel("localhost\0.example.com"));
show_call('gethostbyaddr nul', fn() => gethostbyaddr("127.0.0.1\0"));

// Names longer than 255 bytes aren't looked up.
show_call('gethostbyname long', fn() => strlen(gethostbyname(str_repeat('0', 300))));
show_call('gethostbynamel long', fn() => gethostbynamel(str_repeat('0', 300)));
