<?php

namespace App\Mail;

use Illuminate\Mail\Mailable;
use Illuminate\Mail\Mailables\Content;
use Illuminate\Mail\Mailables\Envelope;

/** Checklist L15: a mailable rendered from a Blade template. */
class WelcomeMail extends Mailable
{
    public function __construct(public string $name) {}

    public function envelope(): Envelope
    {
        return new Envelope(subject: "Welcome to nphp, {$this->name}");
    }

    public function content(): Content
    {
        return new Content(view: 'mail.welcome');
    }
}
