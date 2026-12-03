<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\SoftDeletes;
use Illuminate\Support\Facades\Auth;

/**
 * `featured` has no cast on purpose: on SQLite and MySQL an uncast boolean reaches JSON as 0 or 1, which is what
 * many real applications send and what the Rust package has to reproduce.
 */
class Post extends Model
{
    use SoftDeletes;

    protected $fillable = [
        'user_id',
        'title',
        'body',
        'votes',
        'featured',
        'rating',
        'published_at',
    ];

    /**
     * A new post belongs to the user who creates it.
     */
    protected static function booted(): void
    {
        static::creating(function (Post $post) {
            $post->user_id ??= Auth::id();
        });
    }

    protected function casts(): array
    {
        return [
            'votes' => 'integer',
            'rating' => 'decimal:2',
            'published_at' => 'datetime',
        ];
    }

    public function user(): BelongsTo
    {
        return $this->belongsTo(User::class);
    }

    public function comments(): HasMany
    {
        return $this->hasMany(Comment::class);
    }

    public function tags(): BelongsToMany
    {
        return $this->belongsToMany(Tag::class)->withPivot('position');
    }
}
