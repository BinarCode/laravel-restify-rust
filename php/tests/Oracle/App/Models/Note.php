<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;

class Note extends Model
{
    protected $fillable = [
        'notable_type',
        'notable_id',
        'body',
    ];

    public function notable(): MorphTo
    {
        return $this->morphTo();
    }
}
