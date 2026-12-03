<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Tag;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Team;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;
use Illuminate\Support\Collection;

/**
 * Anyone reads teams. Admins change them. A user may add themselves to a team; an admin adds anyone. Only admins
 * remove members, replace the member list, or tag a team. Nobody may replace a team's tags: there is no syncTags.
 */
class TeamPolicy
{
    public function allowRestify(User $user): bool
    {
        return true;
    }

    public function show(User $user, Team $team): bool
    {
        return true;
    }

    public function store(User $user): bool
    {
        return true;
    }

    public function update(User $user, Team $team): bool
    {
        return $user->isAdmin();
    }

    public function delete(User $user, Team $team): bool
    {
        return $user->isAdmin();
    }

    public function attachUsers(User $user, Team $team, User $member): bool
    {
        return $user->isAdmin() || $user->is($member);
    }

    public function detachUsers(User $user, Team $team, User $member): bool
    {
        return $user->isAdmin();
    }

    public function syncUsers(User $user, Team $team, Collection $members): bool
    {
        return $user->isAdmin();
    }

    public function attachTags(User $user, Team $team, Tag $tag): bool
    {
        return $user->isAdmin();
    }

    public function detachTags(User $user, Team $team, Tag $tag): bool
    {
        return $user->isAdmin();
    }
}
