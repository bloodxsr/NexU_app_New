import React, { useRef, useEffect } from 'react';
import { Send, Hash } from 'lucide-react';
import './MatrixProtocol.css';

export default function MatrixChatArea({
    channelName,
    messages,
    isLoading,
    draft,
    setDraft,
    onSend,
    isSending,
    postError,
    currentUserId
}) {
    const messagesEndRef = useRef(null);

    const scrollToBottom = () => {
        messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' });
    };

    useEffect(() => {
        scrollToBottom();
    }, [messages]);

    const handleKeyDown = (e) => {
        if (e.key === 'Enter' && !e.shiftKey) {
            e.preventDefault();
            if (draft.trim() && !isSending) {
                onSend();
            }
        }
    };

    return (
        <div className="matrix-chat-area">
            <div className="matrix-chat-header">
                <h2><span className="room-icon"><Hash size={20} /></span> {channelName || 'Select a channel'}</h2>
            </div>

            <div className="matrix-messages-container">
                {isLoading ? (
                    <div className="matrix-loading">Loading messages...</div>
                ) : messages.length === 0 ? (
                    <div className="matrix-empty-state">No messages in this channel yet.</div>
                ) : (
                    <div className="matrix-message-list">
                        {messages.map(message => {
                            const isMine = message.sender_id === currentUserId;
                            return (
                                <div key={message.id} className={`matrix-message ${isMine ? 'mine' : 'theirs'}`}>
                                    <div className="matrix-message-avatar">
                                        {message.sender_email.charAt(0).toUpperCase()}
                                    </div>
                                    <div className="matrix-message-content">
                                        <div className="matrix-message-meta">
                                            <span className="matrix-message-sender">{message.sender_email}</span>
                                            <span className="matrix-message-time">
                                                {new Date(message.created_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
                                            </span>
                                        </div>
                                        <div className="matrix-message-body">
                                            {message.body}
                                        </div>
                                    </div>
                                </div>
                            );
                        })}
                        <div ref={messagesEndRef} />
                    </div>
                )}
            </div>

            <div className="matrix-composer-container">
                {postError && <div className="matrix-error-message">{postError}</div>}
                <div className="matrix-composer">
                    <textarea
                        value={draft}
                        onChange={(e) => setDraft(e.target.value)}
                        onKeyDown={handleKeyDown}
                        placeholder={channelName ? `Message #${channelName}` : "Select a channel to message"}
                        disabled={!channelName || isSending}
                        rows={1}
                    />
                    <button
                        className="matrix-send-btn"
                        onClick={onSend}
                        disabled={!channelName || !draft.trim() || isSending}
                    >
                        <Send size={18} />
                    </button>
                </div>
            </div>
        </div>
    );
}
