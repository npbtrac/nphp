<?php

namespace Tests\Feature;

use App\Mail\WelcomeMail;
use Illuminate\Support\Facades\Mail;
use PHPUnit\Framework\Attributes\Group;
use Tests\TestCase;

#[Group('L15')]
class L15MailTest extends TestCase
{
    public function test_mail_is_written_to_the_log(): void
    {
        config(['mail.default' => 'log']);
        $name = 'Ann '.bin2hex(random_bytes(4));

        Mail::to('ann@example.com')->send(new WelcomeMail($name));

        $log = file_get_contents(storage_path('logs/laravel.log'));
        $this->assertStringContainsString("Subject: Welcome to nphp, {$name}", $log);
        $this->assertStringContainsString('To: ann@example.com', $log);
        $this->assertStringContainsString("Hello {$name},", $log);
    }
}
