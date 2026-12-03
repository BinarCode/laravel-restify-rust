<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Models;

use Illuminate\Database\Eloquent\Model;

/**
 * The rows of `tags`, as a second model with its own policy, so a repository can be public without changing what
 * the tags repository does.
 */
class Label extends Model
{
    protected $table = 'tags';

    protected $fillable = [
        'name',
    ];
}
