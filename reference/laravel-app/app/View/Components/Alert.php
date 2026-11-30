<?php

namespace App\View\Components;

use Illuminate\View\Component;
use Illuminate\View\View;

/** Checklist L03: a class-based Blade component. */
class Alert extends Component
{
    public function __construct(public string $type = 'info') {}

    public function render(): View
    {
        return view('components.alert');
    }
}
