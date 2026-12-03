<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Tag;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * Tags are managed by admins: other users cannot use the repository at all.
 */
class TagPolicy
{
    public function allowRestify(User $user): bool
    {
        return $user->isAdmin();
    }

    public function show(User $user, Tag $tag): bool
    {
        return true;
    }

    public function store(User $user): bool
    {
        return true;
    }

    public function update(User $user, Tag $tag): bool
    {
        return true;
    }

    public function delete(User $user, Tag $tag): bool
    {
        return true;
    }
}
