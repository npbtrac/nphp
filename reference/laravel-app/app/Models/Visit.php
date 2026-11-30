<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Attributes\Fillable;
use Illuminate\Database\Eloquent\Model;

/** Written by the RecordVisit queue job (checklist L14). */
#[Fillable(['label'])]
class Visit extends Model {}
