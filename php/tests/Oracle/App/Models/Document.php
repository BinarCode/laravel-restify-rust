<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Models;

use Illuminate\Database\Eloquent\Model;

class Document extends Model
{
    protected $fillable = [
        'title',
        'attachment',
        'attachment_name',
        'attachment_size',
        'cover',
        'source',
        'appendix',
    ];
}
