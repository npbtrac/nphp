<?php

namespace Tests\Feature;

use Illuminate\Support\Facades\Crypt;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

/** Across real HTTP requests this is also checked by `ref.sh check`. */
#[Group('L08')]
class L08CookieTest extends TestCase
{
    public function test_cookies_are_encrypted_and_decrypted(): void
    {
        $response = $this->get('/cookie/set');
        $response->assertCookie('nphp_demo', 'secret-value');
        $raw = $response->getCookie('nphp_demo', decrypt: false)->getValue();
        $this->assertStringNotContainsString('secret-value', $raw);
        $this->assertStringEndsWith('secret-value', Crypt::decryptString($raw));

        $this->withCookie('nphp_demo', 'secret-value')->get('/cookie/get')->assertSeeText('secret-value');
    }

    public function test_tampered_cookies_are_ignored(): void
    {
        $this->withUnencryptedCookie('nphp_demo', 'forged')->get('/cookie/get')->assertSeeText('none');
    }
}
